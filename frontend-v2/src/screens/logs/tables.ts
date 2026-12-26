import * as format from "@/format/format";
import { openJob } from "@/panels/job/job";
import { say } from "@/text/text";
import type { Notice } from "@/ui/notice";
import { NOTHING, type TableSpec, type Tone } from "@/ui/table/columns";
import { actionOf, actorOf, eventOf, hasFailed, lineOf, rawOf } from "./audit";
import type { AuditRecord, IndexRun, PastJob } from "./data";
import { showEntry } from "./Entry";

const common = { select: "one", actions: [] } as const;

/** Rows that look alike, such as two records of one second, are told apart by their number. */
export function numbered<Row, Named extends Row & { id: string }>(rows: readonly Row[], nameOf: (row: Row) => string, more: (row: Row, id: string) => Named): Named[] {
  const seen = new Map<string, number>();
  return rows.map((row) => {
    const name = nameOf(row);
    const n = (seen.get(name) ?? 0) + 1;
    seen.set(name, n);
    return more(row, `${name}|${n}`);
  });
}

export type AuditRow = AuditRecord & { id: string; repoName: string };
export const auditTable: TableSpec<AuditRow> = {
  ...common, id: "logs-audit", rowId: (r) => r.id, sort: { column: "ts", descending: true }, empty: "logs:audit.empty", open: (r) => showEntry(auditTable, r, rawOf(r)),
  columns: [
    { id: "ts", title: "logs:columns.when", card: "note", cell: { kind: "time", fresh: true, value: (r) => r.ts } },
    { id: "event", title: "logs:columns.event", card: "value", cell: { kind: "text", value: eventOf, tone: (r) => (hasFailed(r) ? "danger" : r.event === "interrupted" ? "warn" : undefined), tip: (r) => (r.rc ? say({ key: "logs:audit.exit", values: { code: r.rc } }) : null) } },
    { id: "action", title: "logs:columns.action", card: "title", cell: { kind: "text", value: actionOf, tip: (r) => r.action } },
    { id: "repo", title: "logs:columns.repo", card: "note", cell: { kind: "text", value: (r) => r.repoName || NOTHING } },
    { id: "summary", title: "logs:columns.summary", card: "note", grows: true, min: 16, max: 200, cell: { kind: "text", value: (r) => lineOf(r) || NOTHING, tip: (r) => [lineOf(r), rawOf(r)].filter(Boolean).join("\n\n") } },
    { id: "actor", title: "logs:columns.by", max: 16, cell: { kind: "text", value: (r) => actorOf(r) || NOTHING } },
  ],
};

const stateTone = ({ state, errors }: PastJob): Tone => (state === "running" || state === "stopped" || state === "interrupted" ? "warn" : state === "failed" || errors > 0 ? "danger" : "ok");
export type JobRow = PastJob & { repoName: string };
export const jobsTable: TableSpec<JobRow> = {
  ...common, id: "logs-activity", rowId: (r) => r.job_id, sort: { column: "started", descending: true }, empty: "logs:activity.empty", open: (r) => openJob(r.job_id),
  columns: [
    { id: "started", title: "logs:columns.started", card: "note", cell: { kind: "time", fresh: true, value: (r) => r.started ?? r.created } },
    { id: "kind", title: "logs:columns.kind", card: "title", cell: { kind: "text", value: (r) => (r.dry ? say({ key: "logs:activity.dry", values: { kind: r.kind_label } }) : r.kind_label) } },
    { id: "repo", title: "logs:columns.repo", card: "note", cell: { kind: "text", value: (r) => r.repoName || NOTHING } },
    { id: "label", title: "logs:columns.what", card: "note", grows: true, min: 12, max: 200, cell: { kind: "text", value: (r) => r.label || NOTHING, tip: (r) => r.label } },
    { id: "state", title: "logs:columns.state", card: "value", cell: { kind: "text", strong: true, tone: stateTone, value: (r) => say({ key: `logs:state.${r.state}` }), tip: (r) => r.error } },
    { id: "progress", title: "logs:columns.progress", align: "end", sort: false, cell: { kind: "text", value: (r) => (r.total ? `${r.done}/${r.total}` : NOTHING) } },
    { id: "took", title: "logs:columns.took", card: "note", cell: { kind: "duration", value: (r) => r.elapsed } },
  ],
};

const TRIGGERS = ["nightly", "new", "delete", "first", "manual"] as const;
/** What started an index run, with the name of whoever did it by hand. */
function triggerOf({ trigger = "", actor }: IndexRun): string {
  const known = TRIGGERS.find((id) => id === trigger);
  const what = known ? say({ key: `logs:indexing.by.${known}` }) : trigger;
  return actor ? say({ key: "logs:indexing.byName", values: { what, name: actorOf({ actor }) } }) : what;
}

/** Written by the server in seconds per stage, under the stage's own name. */
function stagesOf({ stages = {}, skipped }: IndexRun): string {
  const left = Array.isArray(skipped) ? skipped : [];
  return [...Object.entries(stages).map(([name, seconds]) => `${name} ${format.duration(seconds)}`), ...(left.length ? [say({ key: "logs:indexing.skipped", values: { stages: left.join(", ") } })] : [])].join(" · ");
}
function troubleOf(r: IndexRun): string {
  if (!r.ok) return r.reason || say({ key: "logs:indexing.failed" });
  const sources = (r.analysis_failed_sources as unknown[] | null | undefined)?.length ?? 0;
  const warned = r.warnings as { count?: number; first?: string[] } | null | undefined;
  return [
    ...Object.entries(r.errors ?? {}).map(([name, error]) => `${name}: ${error}`), ...(sources ? [say({ key: "logs:indexing.sources", values: { count: sources } })] : []),
    ...(warned?.count ? [`${say({ key: "logs:indexing.warnings", values: { count: warned.count } })}: ${warned.first?.[0] ?? ""}`] : []),
  ].join(" · ");
}

export type RunRow = IndexRun & { id: string; repoName: string };
export const runsTable: TableSpec<RunRow> = {
  ...common, id: "logs-indexing", rowId: (r) => r.id, sort: { column: "finished", descending: true }, empty: "logs:indexing.empty", open: (r) => showEntry(runsTable, r),
  columns: [
    { id: "finished", title: "logs:columns.finished", card: "note", cell: { kind: "time", fresh: true, value: (r) => r.ts_epoch ?? r.ts } },
    { id: "repo", title: "logs:columns.repo", card: "title", cell: { kind: "text", value: (r) => r.repoName || NOTHING } },
    { id: "trigger", title: "logs:columns.trigger", card: "note", cell: { kind: "text", value: (r) => triggerOf(r) || NOTHING } },
    { id: "result", title: "logs:columns.result", card: "value", sort: { by: "value", key: (r) => Number(r.ok) }, cell: { kind: "text", strong: true, tone: (r) => (r.ok ? "ok" : "danger"), value: (r) => say({ key: r.ok ? "logs:indexing.ok" : "logs:indexing.failed" }) } },
    { id: "took", title: "logs:columns.took", card: "note", cell: { kind: "duration", value: (r) => r.elapsed ?? NOTHING } },
    { id: "stages", title: "logs:columns.stages", grows: true, min: 14, max: 200, cell: { kind: "text", value: (r) => stagesOf(r) || NOTHING, tip: stagesOf } },
    { id: "detail", title: "logs:columns.detail", card: "note", min: 7, max: 28, cell: { kind: "text", value: (r) => troubleOf(r) || NOTHING, tone: (r) => (r.ok ? "warn" : "danger"), tip: troubleOf } },
  ],
};

export type NoticeRow = Notice & { id: string };
export const noticesTable: TableSpec<NoticeRow> = {
  ...common, id: "logs-notices", rowId: (r) => r.id, sort: { column: "at", descending: true }, empty: "logs:notices.empty", open: (r) => showEntry(noticesTable, r),
  columns: [
    { id: "at", title: "logs:columns.time", card: "note", cell: { kind: "time", fresh: true, value: (r) => r.at } },
    { id: "message", title: "logs:columns.message", card: "title", grows: true, min: 16, max: 300, cell: { kind: "text", value: (r) => r.message, tip: (r) => r.message, tone: (r) => (r.kind === "error" ? "danger" : r.kind === "warn" ? "warn" : undefined) } },
  ],
};
