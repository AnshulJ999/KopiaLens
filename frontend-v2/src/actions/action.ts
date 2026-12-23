import type { Icon } from "@phosphor-icons/react";
import type { RepoKind } from "@/data/app";
import { say, type Text } from "@/text/text";

/** How much KopiaLens may change in a repository (Settings > Permissions), least first. */
export const LEVELS = ["read_only", "restores", "non_destructive", "full"] as const;
export type Level = (typeof LEVELS)[number];

/** What decides whether an action may run here. The server decides again; this is what is shown. */
export interface Permissions {
  repoKind: RepoKind;
  level: Level;
  /** kopia itself holds this connection read-only. */
  connectedReadOnly: boolean;
  /** Pro features this licence doesn't include. */
  lockedFeatures: ReadonlySet<string>;
  /** The ones that carry the Pro mark: sample data runs them all, and still says which are Pro. */
  markedFeatures: ReadonlySet<string>;
}

export interface ActionChoice { id: string; label: Text }

/**
 * Something the user can do to one or more things of the same kind (files, snapshots, sources).
 * Defined once; the right-click menu, the "…" button, toolbars, panel footers and shortcuts are all
 * built from it, so they always agree.
 */
export interface Action<Thing> {
  id: string;
  label: (things: readonly Thing[]) => Text;
  /** Its name in the bar that shows while rows are picked, which has said how many already. Left out, it isn't there. */
  short?: Text;
  icon: Icon;
  /** Red, and its confirm is only ever clicked, never answered with Enter. */
  danger?: boolean;
  /** The repository kinds that have this at all; every kind when left out. */
  repoKinds?: readonly RepoKind[];
  /** The level it needs. Leave out when it changes nothing in the repository. */
  needs?: Exclude<Level, "read_only">;
  /** The Pro feature it belongs to. */
  feature?: string;
  /** False when it can never work for these things: it is then not shown. */
  applies?: (things: readonly Thing[]) => boolean;
  /** Why it can't run right now although it could: it is then shown greyed, with this reason. */
  blocked?: (things: readonly Thing[]) => Text | null;
  /** It comes with a choice, such as for how long: a list opens beside it. Where these things leave no choice (an empty list), it is an ordinary entry. */
  choices?: readonly ActionChoice[] | ((things: readonly Thing[]) => readonly ActionChoice[]);
  /** `choice` is the id of the one that was picked, where there are choices. */
  run: (things: readonly Thing[], choice?: string) => void | Promise<void>;
}

/** The same action for other things that stand for these, such as a table's rows for files. */
export const actionFor = <Row, Thing>(action: Action<Thing>, thingOf: (row: Row) => Thing): Action<Row> => {
  const { label, applies, blocked, choices, run, ...rest } = action;
  const all = (rows: readonly Row[]) => rows.map(thingOf);
  return {
    ...rest,
    ...(choices && { choices: typeof choices === "function" ? (rows: readonly Row[]) => choices(all(rows)) : choices }),
    label: (rows) => label(all(rows)),
    run: (rows, choice) => run(all(rows), choice),
    ...(applies && { applies: (rows: readonly Row[]) => applies(all(rows)) }),
    ...(blocked && { blocked: (rows: readonly Row[]) => blocked(all(rows)) }),
  };
};

export type ActionState =
  | { shown: false }
  | { shown: true; reason: string | null; pro: boolean };

const mayRun = (needs: Level, level: Level) => LEVELS.indexOf(level) >= LEVELS.indexOf(needs);

/** Why the repository's permissions don't allow something that needs this level; null when they do. */
export function whyOff(needs: Exclude<Level, "read_only">, may: Permissions): string | null {
  if (may.repoKind !== "kopia" || mayRun(needs, may.level)) return null;
  if (may.connectedReadOnly) return say({ key: "actions:off.connectedReadOnly" });
  return say({
    key: "actions:off.mode",
    values: { mode: say({ key: `actions:level.${may.level}` }), needs: say({ key: `actions:level.${needs}` }) },
  });
}

/** Whether an action is shown for these things, why it is greyed, and whether it carries the Pro mark. */
export function stateOf<Thing>(action: Action<Thing>, things: readonly Thing[], may: Permissions): ActionState {
  if (action.repoKinds && !action.repoKinds.includes(may.repoKind)) return { shown: false };
  if (things.length === 0 || action.applies?.(things) === false) return { shown: false };
  const pro = !!action.feature && may.markedFeatures.has(action.feature);
  const blocked = action.blocked?.(things);
  return { shown: true, reason: blocked ? say(blocked) : action.needs ? whyOff(action.needs, may) : null, pro };
}
