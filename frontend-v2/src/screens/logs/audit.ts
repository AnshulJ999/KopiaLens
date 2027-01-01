import { limitsInWords } from "@/actions/speedLimits";
import { folderOf } from "@/data/owners";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { FIELDS } from "@/panels/settings/fields";
import { i18next } from "@/text/i18n";
import { say } from "@/text/text";
import type { AuditRecord } from "./data";

const t = i18next.getFixedT(null, "logs");

type Facts = Record<string, unknown>;
const factsOf = (r: AuditRecord): Facts => r.summary ?? {};
const number = (value: unknown): number => Number(value ?? 0) || 0;
const text = (value: unknown): string => (typeof value === "string" ? value : typeof value === "object" ? JSON.stringify(value) : String(value));
const capital = (s: string): string => s.charAt(0).toUpperCase() + s.slice(1);

export const hasFailed = (r: AuditRecord): boolean => (r.rc !== null && r.rc !== undefined && r.rc !== 0) || number(factsOf(r).errors) > 0;

/** Who asked for it: a person, a token, or KopiaLens itself. */
export function actorOf({ actor }: Pick<AuditRecord, "actor">): string {
  if (!actor) return "";
  if (actor === "system") return "KopiaLens";
  return actor.startsWith("token:") ? t("audit.token", { name: actor.slice("token:".length) }) : actor;
}

const EVENTS = ["executed", "generated", "dry-run", "mount", "unmount", "config", "interrupted", "canceled"] as const;
export function eventOf(r: AuditRecord): string {
  if (hasFailed(r)) return t("audit.event.failed");
  if (factsOf(r).dry === true) return t("audit.event.dry-run");
  const known = EVENTS.find((e) => e === r.event);
  return known ? t(`audit.event.${known}`) : capital(r.event);
}

const ACTIONS = [
  "remove-files", "remove-files-chunked", "remove-files-commands", "snapshot-delete", "snapshot-delete-commands", "remove-plan", "remove-bat", "prune-versions", "policy-write", "policy-set",
  "policy-delete", "policy-import", "policy-backup", "policy-restore", "snapshot-create", "snapshot-pin", "snapshot-verify", "snapshot-estimate", "write-mode", "encryption-level", "encryption-reset", "blob-stats", "repo-attach", "repo-remove", "repo-unlock",
  "source-delete", "move-history", "snapshot-description", "mount", "unmount", "download", "approval", "approval-approve", "approval-deny", "token-create", "token-edit", "token-revoke", "engine-choice", "engine-pause", "engine-resume", "engine-pause-source",
  "engine-resume-source", "client-scripts", "repo-limits", "repo-password", "notification-profile", "notification-profile-delete", "repo-connect", "repo-create", "repo-reconnect", "repo-take-connection", "repo-readonly", "repo-set-client", "export", "import", "index_recovered",
  "settings", "account-create", "account-password", "account-rename", "account-split", "account-join", "password-reset", "sign-in", "sign-out-all", "index-pause", "index-resume", "index-start", "index-stop",
  "recovery-key-create", "recovery-key-replace", "recovery-key-remove", "recovery-key-use", "recovery-key-check", "recovery-key-allow",
] as const;
export function actionOf(r: AuditRecord): string {
  if (r.action === "policy-write" && factsOf(r).then) return t("audit.excludeDelete");
  if (r.action === "restore" && r.event === "config") return t("audit.restoreSettings");
  const known = ACTIONS.find((a) => a === r.action);
  return known ? t(`audit.action.${known}`) : capital(r.action.replace(/[-_]/g, " "));
}

/** Everything that was recorded, as it was: for the tooltip and the details. */
export const rawOf = (r: AuditRecord): string => Object.entries(factsOf(r)).map(([name, value]) => `${name}=${text(value)}`).join("  ");

/** Whose policy it was. */
const policyOf = (target: unknown): string => (!target || target === "global" ? t("audit.global") : folderOf(text(target)));

/** What nobody wrote a sentence for shows its facts, without the ones that say nothing. */
function listed(s: Facts): string {
  const isEmpty = (name: string, value: unknown) => value === null || value === "" || value === false || name === "dry" || (name === "errors" && !value) || (name === "batches" && number(value) <= 1);
  return Object.entries(s).filter(([name, value]) => !isEmpty(name, value)).map(([name, value]) => `${name.replace(/_/g, " ")}: ${text(value)}`).join(" · ");
}

const several = (value: unknown): unknown[] => (Array.isArray(value) ? value : value ? [value] : []);
/** One source by its folder, several by their number. */
const sourcesOf = (value: unknown): string => {
  const sources = several(value);
  return sources.length === 1 ? folderOf(text(sources[0])) : t("audit.sources", { count: sources.length });
};
/** What a plan, a script or a command is for. */
const planned = (s: Facts): string => {
  const items = t("audit.items", { count: number(s.items) });
  return s.everywhere ? t("audit.itemsIn", { items, sources: t("audit.everySource") }) : several(s.sources).length ? t("audit.itemsIn", { items, sources: sourcesOf(s.sources) }) : items;
};
const snapshotOf = (id: unknown): string => t("audit.snapshotId", { id: text(id ?? "?").slice(0, 8) });
const change = (s: Facts, nameIt: (value: unknown) => string = text): string => t("audit.change", { from: nameIt(s.from ?? "?"), to: nameIt(s.to ?? "?") });
const pauseOf = (hours: unknown): string => (number(hours) ? t("audit.paused.hours", { count: number(hours) }) : t("audit.paused.open"));
const ACCESS = ["read_only", "restores", "non_destructive", "full"] as const;
const accessOf = (value: unknown): string => {
  const known = ACCESS.find((id) => id === value);
  return known ? say({ key: `actions:level.${known}` }) : text(value);
};
const ENCRYPTION = ["off", "index", "full"] as const;
const encryptionOf = (value: unknown): string => {
  const known = ENCRYPTION.find((id) => id === value);
  return known ? t(`audit.encryption.${known}`) : text(value);
};
const tokenOf = (s: Facts): string =>
  t(s.expires ? "audit.tokenUntil" : "audit.tokenOpen", { name: text(s.name ?? "?"), access: accessOf(s.mode), day: s.expires ? format.day(number(s.expires)) : "" });

/** The names and choices of settings stand in the texts of the Settings window, for most of them. */
const written = (...keys: string[]): string => {
  const key = keys.find((k) => i18next.exists(k));
  return key ? (i18next.t as unknown as (key: string) => string)(key) : "";
};
const FIELD: Readonly<Record<string, { kind: string } | undefined>> = FIELDS;
function valueOf(name: string, value: unknown, other: unknown): string {
  // A switch nobody touched yet has no value
  if (value === null && typeof other === "boolean") return written(other ? "settings:off" : "settings:on");
  if (value === null || value === undefined || value === "") return written("settings:none");
  if (typeof value === "boolean") return written(value ? "settings:on" : "settings:off");
  if (FIELD[name]?.kind === "time") return number(value) ? format.duration(number(value)) : written("settings:off");
  return written(`settings:choices.${name}.${String(value).replace(".", "_")}`) || text(value);
}
function settingOf({ name, ...values }: { name: string; from?: unknown; to?: unknown }): string {
  const label = written(`settings:labels.${name}`, `config:names.kopialens_${name}`) || capital(name.replaceAll("_", " "));
  return "to" in values ? t("audit.setting", { name: label, from: valueOf(name, values.from, values.to), to: valueOf(name, values.to, values.from) }) : label;
}

/** Actions with one plain line, by the name the server records. */
const LINES: Partial<Record<string, (s: Facts, done: "done" | "would") => string>> = {
  "source-delete": (s, done) => t(`audit.sourceDeleted.${s.policy ? "withPolicy" : "alone"}.${done}`, { source: folderOf(text(s.source ?? "?")) }),
  "remove-plan": planned,
  "remove-files-commands": (s) => t("audit.commandsFor", { what: planned(s) }),
  "remove-bat": (s) => t("audit.scriptFor", { file: text(s.filename ?? "?"), what: planned(s) }),
  "move-history": (s) => t("audit.merged", { from: text(s.src ?? "?"), to: text(s.dst ?? "?") }),
  "snapshot-description": (s) => snapshotOf(s.snapshot),
  mount: (s) => t("audit.mountedAt", { snapshot: snapshotOf(s.snapshot_id), place: text(s.mountpoint ?? "?") }),
  download: (s) => text(s.path ?? "?"),
  approval: (s) => text(s.label ?? s.route ?? "?"),
  "approval-approve": (s) => t("audit.askedBy", { what: text(s.label ?? "?"), name: text(s.token ?? "?") }),
  "approval-deny": (s) => t("audit.askedBy", { what: text(s.label ?? "?"), name: text(s.token ?? "?") }),
  "token-create": tokenOf,
  "token-edit": tokenOf,
  "token-revoke": (s) => text(s.name ?? "?"),
  "write-mode": (s) => change(s, accessOf),
  "encryption-level": (s) => encryptionOf(s.level),
  "engine-choice": (s) => t(s.choice === "kopialens" ? "audit.backups.kopialens" : "audit.backups.other"),
  "engine-pause": (s) => pauseOf(s.hours),
  "engine-pause-source": (s) => `${folderOf(text(s.source ?? "?"))}: ${pauseOf(s.hours)}`,
  "engine-resume-source": (s) => folderOf(text(s.source ?? "?")),
  "client-scripts": (s) => t(s.enable ? "audit.scripts.on" : "audit.scripts.off"),
  "repo-limits": (s) => limitsInWords({ upload: number(s.upload), download: number(s.download) }),
  "repo-password": (s) => (s.put_back ? t("audit.passwordPutBack") : ""),
  "notification-profile": (s) => text(s.profile ?? "?"),
  "notification-profile-delete": (s) => text(s.profile ?? "?"),
  "repo-connect": (s) => text(s.config ?? "?"),
  "repo-create": (s) => text(s.config ?? "?"),
  "repo-attach": (s) => text(s.config ?? "?"),
  "repo-unlock": () => "",
  "repo-reconnect": () => "",
  "repo-take-connection": (s) => change(s),
  "repo-readonly": (s) => t(s.on ? "audit.readOnly.on" : "audit.readOnly.off"),
  "repo-set-client": (s) => ("description" in s ? t("audit.description", { text: text(s.description ?? "") }) : t("audit.connectedAs", { to: text(s.to ?? "?"), from: text(s.from ?? "?") })),
  "repo-remove": (s) => [text(s.name ?? "?"), ...(number(s.failed) ? [t("audit.filesLeft", { count: number(s.failed) })] : [])].join(" · "),
  "policy-backup": (s) => text(s.file ?? ""),
  "policy-restore": (s) => t("audit.fromBackup", { name: text(s.file ?? "?") }),
  export: (s) => capital(several(s.groups).map(text).join(", ")),
  import: (s) => several(s.files).map(text).join(", "),
  settings: (s) => (several(s.changes) as Parameters<typeof settingOf>[0][]).map(settingOf).join(" · "),
  "account-create": (s) => text(s.name ?? "?"),
  "account-password": (s) => (s.both ? t("audit.bothPasswords") : ""),
  "account-rename": (s) => change(s),
  "account-split": () => "",
  "account-join": () => "",
  "password-reset": () => t("audit.withRecoveryKey"),
  "sign-in": (s) => t(s.on ? "audit.readOnly.on" : "audit.readOnly.off"),
  "sign-out-all": () => "",
  "index-pause": (s) => pauseOf(s.hours),
  "index-resume": () => "",
  "index-start": () => "",
  "index-stop": () => "",
  "recovery-key-create": (s) => t("audit.recovery.covers", { count: number(s.repos) }),
  "recovery-key-replace": (s) => [t("audit.recovery.covers", { count: number(s.repos) }), ...(s.leaked ? [t("audit.recovery.leaked")] : [])].join(" · "),
  "recovery-key-remove": (s) => (number(s.left) ? t("audit.recovery.left", { count: number(s.left) }) : ""),
  "recovery-key-use": () => "",
  "recovery-key-check": () => "",
  "recovery-key-allow": () => "",
};

function sentence(r: AuditRecord, s: Facts): string | null {
  const done = r.event === "executed" && s.dry !== true ? "done" : "would";
  switch (r.action) {
    case "prune-versions": return t(`audit.pruned.${done}`, { count: number(s.versions), name: nameOf(text(s.path ?? "")) || t("audit.aFile"), snapshots: t("audit.snapshots", { count: number(s.snapshots) }) });
    case "remove-files": case "remove-files-chunked": {
      const items = t("audit.items", { count: number(s.items ?? number(s.filenames) + number(s.object_ids)) });
      const line = several(s.source).length ? t(`audit.removedFrom.${done}`, { items, source: sourcesOf(s.source) }) : t(`audit.removed.${done}`, { items });
      return number(s.batches) > 1 ? `${line} ${t("audit.batches", { count: number(s.batches) })}` : line;
    }
    case "snapshot-delete": return t(`audit.deleted.${done}`, { snapshots: t("audit.snapshots", { count: number(s.snapshots ?? s.deleted ?? s.would_delete ?? s.ids) }) });
    case "restore": return r.event === "config" ? t("audit.fromBackup", { name: text(s.backup ?? "?") }) : t(number(s.items) > 1 ? "audit.restoredMany" : "audit.restored", { target: text(s.target ?? "?"), items: t("audit.items", { count: number(s.items) }) });
    case "maintenance": return t(s.full ? "audit.maintenance.full" : "audit.maintenance.quick") + (s.safety === "none" ? t("audit.maintenance.none") : "");
    case "policy-write": {
      const policies = t("audit.policies", { count: number(s.writes) });
      if (!s.then) return t("audit.savedPolicies", { policies });
      return t(`audit.excluded.${done}`, { items: t("audit.items", { count: number((s.then_detail as Facts | undefined)?.items) }), policies });
    }
    case "policy-set": {
      const [added, removed] = [number(s.add), number(s.remove)];
      const rules = [...(added ? [t("audit.rulesAdded", { count: added })] : []), ...(removed ? [t("audit.rulesRemoved", { count: removed })] : [])].join(", ");
      return rules ? t("audit.policyRules", { policy: policyOf(s.target), rules }) : t("audit.policySaved", { policy: policyOf(s.target) });
    }
    case "policy-delete": return t("audit.policyDeleted", { policy: policyOf(s.target) });
    case "snapshot-delete-commands": return t("audit.commandsFor", { what: t("audit.snapshots", { count: number(s.ids) }) });
    case "snapshot-verify": {
      const checked = number(s.sources) ? t("audit.sources", { count: number(s.sources) }) : t("audit.everySource");
      return number(s.percent) ? t("audit.verifiedFiles", { checked, percent: number(s.percent) }) : t("audit.verified", { checked });
    }
    case "snapshot-estimate": return t("audit.estimated", { path: text(s.path ?? "?") });
    case "snapshot-create": return t("audit.snapshotOf", { path: s.path ? text(s.path) : folderOf(text(s.source ?? "?")) });
    case "snapshot-pin": return t(s.remove ? "audit.unpinned" : "audit.pinned", { snapshots: t("audit.snapshots", { count: number(s.snapshots) }) });
    default: return LINES[r.action]?.(s, done) ?? null;
  }
}

/** What happened, in a sentence. */
export function lineOf(r: AuditRecord): string {
  const s = factsOf(r);
  // Neither done nor planned: what it was about, and that it broke off
  if (r.event === "interrupted" || r.event === "canceled") return t(`audit.${r.event}`, { what: text(s.label ?? "") || actionOf(r) });
  if (s.removed_nothing) return t("audit.removedNothing");
  const line = sentence(r, s);
  if (line === null) return listed(s);
  return [
    ...(line ? [line] : []),
    ...(number(s.already_gone) ? [t("audit.alreadyGone", { count: number(s.already_gone) })] : []),
    ...(number(s.kept_last) ? [t("audit.keptLast", { count: number(s.kept_last) })] : []),
    ...(number(s.kept_existing) ? [t("audit.keptExisting", { count: number(s.kept_existing) })] : []),
    ...(number(s.removed_unfinished) ? [t("audit.removedUnfinished", { count: number(s.removed_unfinished) })] : []),
    ...(Array.isArray(s.maybe_incomplete) && s.maybe_incomplete.length ? [t("audit.maybeIncomplete", { count: s.maybe_incomplete.length })] : []),
    ...(number(s.errors) ? [t("audit.errors", { count: number(s.errors) })] : []),
    ...(s.stopped ? [t("audit.stopped")] : []),
  ].join(" · ");
}
