import { folderOf } from "@/data/owners";
import { nameOf } from "@/format/paths";
import { i18next } from "@/text/i18n";
import type { AuditRecord } from "./data";

const t = i18next.getFixedT(null, "logs");

type Facts = Record<string, unknown>;
const factsOf = (r: AuditRecord): Facts => r.summary ?? {};
const number = (value: unknown): number => Number(value ?? 0) || 0;
const text = (value: unknown): string => (typeof value === "string" ? value : typeof value === "object" ? JSON.stringify(value) : String(value));
const capital = (s: string): string => s.charAt(0).toUpperCase() + s.slice(1);

export const hasFailed = (r: AuditRecord): boolean => (r.rc !== null && r.rc !== undefined && r.rc !== 0) || number(factsOf(r).errors) > 0;

/** Who asked for it: a person, a token, or KopiaLens itself. */
export function actorOf({ actor }: AuditRecord): string {
  if (!actor) return "";
  if (actor === "system") return "KopiaLens";
  return actor.startsWith("token:") ? t("audit.token", { name: actor.slice("token:".length) }) : actor;
}

const EVENTS = ["executed", "generated", "dry-run", "mount", "unmount", "config"] as const;
export function eventOf(r: AuditRecord): string {
  if (hasFailed(r)) return t("audit.event.failed");
  if (factsOf(r).dry === true) return t("audit.event.dry-run");
  const known = EVENTS.find((e) => e === r.event);
  return known ? t(`audit.event.${known}`) : capital(r.event);
}

const ACTIONS = [
  "remove-files", "remove-files-chunked", "remove-files-commands", "snapshot-delete", "snapshot-delete-commands", "remove-plan", "remove-bat", "prune-versions", "policy-write", "policy-set",
  "policy-delete", "policy-import", "policy-backup", "policy-restore", "snapshot-create", "snapshot-pin", "snapshot-verify", "snapshot-estimate", "write-mode", "encryption-level", "encryption-reset", "blob-stats", "repo-attach", "repo-remove", "repo-unlock",
] as const;
export function actionOf(r: AuditRecord): string {
  if (r.action === "policy-write" && factsOf(r).then) return t("audit.excludeDelete");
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

function sentence(r: AuditRecord, s: Facts): string | null {
  const done = r.event === "executed" && s.dry !== true ? "done" : "would";
  switch (r.action) {
    case "prune-versions": return t(`audit.pruned.${done}`, { count: number(s.versions), name: nameOf(text(s.path ?? "")) || t("audit.aFile"), snapshots: t("audit.snapshots", { count: number(s.snapshots) }) });
    case "remove-files": case "remove-files-chunked": {
      const items = t("audit.items", { count: number(s.items ?? number(s.filenames) + number(s.object_ids)) });
      const line = s.source ? t(`audit.removedFrom.${done}`, { items, source: folderOf(text(s.source)) }) : t(`audit.removed.${done}`, { items });
      return number(s.batches) > 1 ? `${line} ${t("audit.batches", { count: number(s.batches) })}` : line;
    }
    case "snapshot-delete": return t(`audit.deleted.${done}`, { snapshots: t("audit.snapshots", { count: number(s.snapshots ?? s.deleted ?? s.would_delete ?? s.ids) }) });
    case "restore": return t(number(s.items) > 1 ? "audit.restoredMany" : "audit.restored", { target: text(s.target ?? "?"), items: t("audit.items", { count: number(s.items) }) });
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
    case "snapshot-create": return t("audit.snapshotOf", { path: text(s.path ?? "?") });
    case "snapshot-pin": return t(s.remove ? "audit.unpinned" : "audit.pinned", { snapshots: t("audit.snapshots", { count: number(s.snapshots) }) });
    default: return null;
  }
}

/** What happened, in a sentence. */
export function lineOf(r: AuditRecord): string {
  const s = factsOf(r);
  const line = sentence(r, s);
  if (line === null) return listed(s);
  return [line, ...(number(s.errors) ? [t("audit.errors", { count: number(s.errors) })] : []), ...(s.stopped ? [t("audit.stopped")] : [])].join(" · ");
}
