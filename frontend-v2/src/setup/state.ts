import { create } from "zustand";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { type Repo, repoKind, setupQuery } from "@/data/app";
import { queryClient } from "@/data/client";
import { designNow } from "@/look/design";
import type { NewKey } from "@/data/recovery";
import type { EncryptionLevel } from "@/panels/account/AccountForm";

export type About = Extract<Answer<"/api/onboarding/state", "get">, { setup_unlocked: true }>;
/** The steps by their numbers. The recovery key is a page of its own inside "protect". */
export const STEPS = ["welcome", "connect", "protect", "start", "summary"] as const;
export type Step = (typeof STEPS)[number] | "key";

/** What the Protect page asks for. Kept here, so going back and forth loses nothing. */
export interface Protection {
  username: string; password: string; again: string;
  level: EncryptionLevel;
  /** One password for signing in and for encryption. */
  same: boolean;
  encryption: string; encryptionAgain: string;
  remember: boolean;
  hosts: string;
}

interface State {
  about: About | null;
  step: Step;
  /** "Change" on the summary: the next Continue leads back there. */
  returns: boolean;
  usedKopia: "yes" | "no" | "backblaze";
  /** The usual folders were filled in once for the first backup. */
  suggested: boolean;
  /** The first backup was left for later. */
  firstLater: boolean;
  added: readonly Repo[];
  protection: "" | "account" | "skipped";
  /** An account was made, though the page it was made on may not be finished. */
  hasAccount: boolean;
  form: Protection;
  /** Encryption was set up here, at the level of the form. */
  hasEncrypted: boolean;
  /** A recovery key that waits to be confirmed. */
  draft: NewKey | null;
  /** Whether this computer's keychain took the key. */
  remembered: string;
  auto: boolean;
  time: string;
}

const EMPTY: Protection = { username: "admin", password: "", again: "", level: "index", same: true, encryption: "", encryptionAgain: "", remember: true, hosts: "" };
export const useSetup = create<State>()(() => ({
  about: null, step: "welcome", returns: false, usedKopia: "yes", suggested: false, firstLater: false, added: [], protection: "", hasAccount: false, form: EMPTY, hasEncrypted: false, draft: null, remembered: "", auto: true, time: "02:00",
}));
const set = useSetup.setState;
export const setForm = (change: Partial<Protection>): void => set(({ form }) => ({ form: { ...form, ...change } }));

/** Opens setup where it was left. */
export function beginSetup(about: About): void {
  if (useSetup.getState().about) return;
  set({
    about, step: about.rerun ? "connect" : about.resume_step || (about.kopia_user ? "connect" : "welcome"), usedKopia: about.kopia_user || "yes", added: about.repos as unknown as Repo[],
    protection: about.protection_chosen ? (about.has_account ? "account" : "skipped") : "", hasAccount: about.has_account,
    form: { ...EMPTY, remember: !about.docker, hosts: about.allowed_hosts.join(", ") },
    // A first setup suggests the night; a time that was chosen before stays.
    auto: about.index_mode !== "off", time: about.index_time_set ? about.index_time || "02:00" : "02:00",
  });
  void api.post("/api/onboarding/begin").catch(() => { /* a reload then starts setup over, which loses nothing */ });
}

export type Way = "first" | "steps" | "page" | "today";
const way = () => designNow<Way>("suway", "first");
/**
 * The repository someone new to kopia has just made, which is empty: its first backup takes the place
 * of an index. For everyone else setup is as it was.
 */
export function firstRepo({ about, usedKopia, added }: Pick<State, "about" | "usedKopia" | "added">): Repo | null {
  if (usedKopia !== "no" || !about || about.rerun || way() === "today") return null;
  return kopiaOnes(added).find(isMade) ?? null;
}
/** Setup ends with the New backup page instead of a step of its own. */
export const endsWithPage = (state: Pick<State, "about" | "usedKopia" | "added">): boolean => way() === "page" && firstRepo(state) !== null;

/** "Run setup again" starts at connecting. */
export const stepsOf = (about: About): readonly (typeof STEPS)[number][] =>
  STEPS.filter((s) => (s !== "welcome" || !about.rerun) && (s !== "start" || !endsWithPage(useSetup.getState())));
export const numberOf = (about: About, step: Step): number => stepsOf(about).indexOf(step === "key" ? "protect" : step);

export function goTo(step: Step): void { set({ step }); }
/** To the step after `from`, or back to the summary it was changed from. */
export function goOn(from: Step): void {
  const { about, returns } = useSetup.getState();
  if (!about) return;
  const next = returns ? "summary" : stepsOf(about)[numberOf(about, from) + 1];
  set({ returns: false, ...(next && { step: next }) });
}
export function change(step: Step): void { set({ step, returns: true }); }

/** What was added in this setup, kept so that going back and forth shows it. */
export const keepRepo = (repo: Repo): void => set((s) => ({ added: [...s.added.filter((r) => r.id !== repo.id), repo] }));
export const dropRepo = (repo: Repo): void => set((s) => ({ added: s.added.filter((r) => r.id !== repo.id) }));
/** Made in this setup, so there is nothing in it yet. */
export const isMade = (repo: Repo): boolean => (repo as { source?: string }).source === "created";

/** Repositories that kopia's schedule and the nightly index are about. */
export const kopiaOnes = (added: readonly Repo[]): Repo[] => added.filter((r) => repoKind(r) === "kopia" && !r.sample);
export const isOnly = (added: readonly Repo[], what: "sample" | "backblaze"): boolean =>
  added.length > 0 && added.every((r) => r.sample || (what === "backblaze" && r.kind === "backblaze")) && (what === "sample" || added.some((r) => r.kind === "backblaze"));

/** The names a server install answers to. */
export async function saveHosts(): Promise<void> {
  const { about, form } = useSetup.getState();
  if (about?.profile === "server") await api.post("/api/access", { allowed_hosts: form.hosts.split(/[\s,]+/).filter(Boolean) } as never);
}

const post = (route: "/api/onboarding/resume" | "/api/onboarding/dismiss" | "/api/onboarding/close") => api.post(route);
export const resumeSetup = (): Promise<void> => post("/api/onboarding/resume").then(() => location.reload());
export const closeSetup = (): Promise<void> => post("/api/onboarding/close").then(() => location.reload());
export const dismissSetup = (): Promise<void> => post("/api/onboarding/dismiss").then(() => queryClient.invalidateQueries({ queryKey: setupQuery.queryKey }));
