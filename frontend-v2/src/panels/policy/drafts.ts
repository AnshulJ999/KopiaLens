import { create } from "zustand";
import { GLOBAL, type PolicyChanges } from "@/data/policies";
import { recall, remember } from "@/state/browser";

/**
 * Changes to policies that aren't saved yet, by repository and policy. They stand apart from what the
 * server says, so an answer that arrives meanwhile never undoes what the user typed.
 */
export interface Draft extends PolicyChanges {
  /** Where a removed rule stood in a typed order, for putting it back. */
  removedAt: Readonly<Record<string, number>>;
}
export const NO_DRAFT: Draft = { add: [], remove: [], delete_policy: false, fields: {}, order: null, removedAt: {} };

type Drafts = Readonly<Record<string, Draft>>;
interface State {
  drafts: Readonly<Record<string, Drafts>>;
  /** Folders whose policy is being written and doesn't exist yet. */
  created: Readonly<Record<string, readonly string[]>>;
}
const KEPT = "kl-policy-drafts";
/** What this browser has of them. */
const read = (): State => {
  const { drafts = {}, created = {} } = recall(KEPT, {}) as Partial<State>;
  return { drafts, created };
};
const useStore = create<State>()(() => {
  const { drafts, created } = read();
  // From an earlier visit, a new policy nothing was written in has nothing to keep.
  return { drafts, created: Object.fromEntries(Object.entries(created).map(([repo, targets]) => [repo, targets.filter((target) => drafts[repo]?.[target])])) };
});
/** What another window wrote is only taken over: writing it back could undo what that window does next. */
let isFromOutside = false;
useStore.subscribe((now) => { if (!isFromOutside) remember(KEPT, { ...now }); });
window.addEventListener("storage", (e) => {
  if (e.key !== KEPT) return;
  isFromOutside = true;
  useStore.setState(read());
  isFromOutside = false;
});

const NONE: Drafts = {};
const NOBODY: readonly string[] = [];

export const useDrafts = (repo: string): Drafts => useStore((s) => s.drafts[repo]) ?? NONE;
export const useCreated = (repo: string): readonly string[] => useStore((s) => s.created[repo]) ?? NOBODY;
export const draftsNow = (repo: string): Drafts => useStore.getState().drafts[repo] ?? NONE;
export const draftNow = (repo: string, target: string): Draft => draftsNow(repo)[target] ?? NO_DRAFT;

export function addCreated(repo: string, target: string): void {
  useStore.setState(({ created }) => ({ created: { ...created, [repo]: [...new Set([...created[repo] ?? [], target])] } }));
}

export const countOf = ({ add, remove, delete_policy, fields, order }: PolicyChanges): number => add.length + remove.length + Number(delete_policy) + Object.keys(fields).length + Number(order !== null);
export const countAll = (drafts: Drafts): number => Object.values(drafts).reduce((sum, d) => sum + countOf(d), 0);
/** How many changes wait in each repository that has some. */
export const waitingNow = (): [repo: string, count: number][] => Object.entries(useStore.getState().drafts).map(([repo, drafts]): [string, number] => [repo, countAll(drafts)]).filter(([, count]) => count > 0);

/** Something was changed since the page was loaded. What was kept from an earlier visit isn't asked about again. */
let isTouched = false;
window.addEventListener("beforeunload", (e) => { if (isTouched && waitingNow().length) e.preventDefault(); });

/** What of a draft is sent. */
export const changesOf = ({ removedAt: _removedAt, ...changes }: Draft): PolicyChanges => changes;

export function changeDraft(repo: string, target: string, change: (draft: Draft) => Partial<Draft>): void {
  isTouched = true;
  useStore.setState(({ drafts }) => {
    const before = drafts[repo]?.[target] ?? NO_DRAFT;
    const next: Draft = { ...before, ...change(before) };
    const { [target]: _changed, ...others } = drafts[repo] ?? NONE;
    return { drafts: { ...drafts, [repo]: countOf(next) ? { ...others, [target]: next } : others } };
  });
}
/** Forgets the changes to these policies, or to all of a repository's. */
export function dropDrafts(repo: string, targets?: readonly string[]): void {
  useStore.setState(({ drafts }) => ({ drafts: { ...drafts, [repo]: targets ? Object.fromEntries(Object.entries(drafts[repo] ?? NONE).filter(([target]) => !targets.includes(target))) : NONE } }));
}

/** Forgets everything about a repository that was removed. */
export function dropRepository(repo: string): void {
  const without = <T>(all: Readonly<Record<string, T>>) => Object.fromEntries(Object.entries(all).filter(([id]) => id !== repo));
  useStore.setState(({ drafts, created }) => ({ drafts: without(drafts), created: without(created) }));
}

/** The rules a save would leave, in their order: the typed one, or the stored one with the new rules last. */
export const orderOf = (own: readonly string[], { add, remove, order }: PolicyChanges): string[] => (order ? [...order] : [...own.filter((r) => !remove.includes(r)), ...add.filter((r) => !own.includes(r))]);

export const addRule = (repo: string, target: string, rule: string): void =>
  changeDraft(repo, target, (d) => ({ add: [...d.add, rule], ...(d.order && { order: [...d.order, rule] }) }));
export const undoAdd = (repo: string, target: string, rule: string): void =>
  changeDraft(repo, target, (d) => ({ add: d.add.filter((r) => r !== rule), ...(d.order && { order: d.order.filter((r) => r !== rule) }) }));
export const removeRule = (repo: string, target: string, rule: string): void =>
  changeDraft(repo, target, (d) => ({ remove: [...d.remove, rule], ...(d.order && { order: d.order.filter((r) => r !== rule), removedAt: { ...d.removedAt, [rule]: d.order.indexOf(rule) } }) }));
export const undoRemove = (repo: string, target: string, rule: string, own: readonly string[]): void =>
  changeDraft(repo, target, (d) => {
    const { [rule]: at = own.indexOf(rule), ...removedAt } = d.removedAt;
    return { remove: d.remove.filter((r) => r !== rule), removedAt, ...(d.order && { order: d.order.toSpliced(Math.min(Math.max(at, 0), d.order.length), 0, rule) }) };
  });

/** The rules typed as one text, one per line: what is new, what is gone, and their order where it matters. */
export function typeRules(repo: string, target: string, own: readonly string[], text: string): void {
  const lines = [...new Set(text.split("\n").map((l) => l.trim()).filter(Boolean))];
  changeDraft(repo, target, (d) => {
    const change = { ...d, add: lines.filter((r) => !own.includes(r)), remove: own.filter((r) => !lines.includes(r)), order: null, removedAt: {} };
    return { ...change, order: JSON.stringify(orderOf(own, change)) === JSON.stringify(lines) ? null : lines };
  });
}

/** A setting's new value; one that is what the policy has already takes the change back. `undefined` undoes it. */
export function setField(repo: string, target: string, path: string, value: unknown, saved: unknown): void {
  const next = value === "" || (Array.isArray(value) && !value.length) ? null : value;
  changeDraft(repo, target, ({ fields }) => {
    const { [path]: _before, ...others } = fields;
    return { fields: next === undefined || JSON.stringify(saved ?? null) === JSON.stringify(next) ? others : { ...others, [path]: next } };
  });
}

export const isGlobal = (target: string): boolean => target === GLOBAL;

/** The policy and the part of it that are open. Kept while other tabs are, and shared by the tab and the pop-up. */
export const SECTIONS = ["exclusions", "retention", "schedule", "files", "compression", "advanced"] as const;
export type Section = (typeof SECTIONS)[number];
export const useSection = create<{ section: Section }>()(() => ({ section: "exclusions" }));
export const openSection = (section: Section): void => useSection.setState({ section });
