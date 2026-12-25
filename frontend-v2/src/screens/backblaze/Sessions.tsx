import { Columns, Rows } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Permissions } from "@/actions/action";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { savePrefs, usePref } from "@/state/prefs";
import { i18next } from "@/text/i18n";
import { cn } from "@/ui/cn";
import { notifyFailure } from "@/ui/notice";
import { Segments } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { ViewError } from "@/ui/ViewError";
import { filesText, Heading, Page } from "./parts";
import { type Sessions as Answer, sessionsQuery } from "./queries";

type Run = Answer["runs"][number];
type Day = Answer["backup_days"][number];
type Uploads = Answer["uploads"][number];

const when = (text: string) => new Date(text.replace(" ", "T")).getTime();
const minutes = ({ started, ended }: Run) => Math.round((when(ended) - when(started)) / 60_000);
function took(run: Run): string | typeof NOTHING {
  const m = minutes(run);
  if (!(m > 0)) return NOTHING;
  return m < 60 ? i18next.t("backblaze:took.minutes", { m }) : i18next.t("backblaze:took.hours", { h: Math.floor(m / 60), m: m % 60 });
}
/** Backblaze writes its days as 20261123, sometimes with a time behind it. */
const isoDay = (text: string) => text.replace(/^(\d{4})(\d{2})(\d{2}).*$/, "$1-$2-$3");

const common = { select: "one", empty: "backblaze:empty", actions: [] } as const;
const days: TableSpec<Day> = {
  ...common, id: "bz-days", rowId: (r) => r.day, sort: { column: "day", descending: true },
  columns: [
    { id: "day", title: "backblaze:columns.day", card: "title", min: 9, cell: { kind: "time", day: true, value: (r) => r.day } },
    { id: "files", title: "backblaze:columns.filesBackedUp", card: "note", cardText: (r) => filesText(r.files ?? 0), min: 9, cell: { kind: "count", value: (r) => r.files } },
    { id: "bytes", title: "backblaze:columns.uploaded", card: "value", min: 8, cell: { kind: "size", value: (r) => r.uploaded ?? r.bytes } },
  ],
};
const runs: TableSpec<Run> = {
  ...common, id: "bz-sessions", rowId: (r) => r.started, sort: { column: "started", descending: true },
  columns: [
    { id: "started", title: "backblaze:columns.started", card: "title", min: 10, cell: { kind: "time", fresh: true, value: (r) => r.started.replace(" ", "T") } },
    { id: "took", title: "backblaze:columns.took", card: "note", min: 6.5, cell: { kind: "text", value: took }, sort: { by: "value", key: minutes } },
    { id: "files", title: "backblaze:columns.files", card: "note", cardText: (r) => filesText(r.files), min: 6, cell: { kind: "count", value: (r) => r.files } },
    { id: "bytes", title: "backblaze:columns.uploaded", card: "value", min: 7, cell: { kind: "size", value: (r) => r.bytes } },
  ],
};
const uploads: TableSpec<Uploads> = {
  ...common, id: "bz-uploads", rowId: (r) => r.date, sort: { column: "date", descending: true },
  columns: [
    { id: "date", title: "backblaze:columns.date", card: "title", min: 10, cell: { kind: "time", day: true, value: (r) => isoDay(r.date) } },
    { id: "success", title: "backblaze:columns.uploadedOk", card: "value", cardText: (r) => filesText(r.success ?? 0), min: 8, cell: { kind: "count", value: (r) => r.success ?? 0 } },
    { id: "fail", title: "backblaze:columns.failed", card: "note", cardText: (r) => i18next.t("backblaze:sessions.failed", { n: format.count(r.fail ?? 0) }), min: 6, cell: { kind: "count", value: (r) => r.fail ?? 0, tone: (r) => (r.fail ? "danger" : "neutral") } },
  ],
};

/** A table of a fixed height, or as tall as the room beside the others. */
const Part = <Row,>({ spec, rows, may, height }: { spec: TableSpec<Row>; rows: readonly Row[]; may: Permissions; height: string }) => (
  <div className={cn("flex flex-col phone:h-auto", height)}><Table spec={spec} rows={rows} may={may} /></div>
);

export function Sessions({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const may = usePermissions(repo);
  const { data, error, refetch } = useTabQuery(sessionsQuery(repo));
  const layout = usePref("bz_sessions_layout") === "beside" ? "beside" : "stacked";
  const beside = layout === "beside";
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : null;
  const { last_30d: month, deletion_events: deletions } = data;
  const tall = beside ? "h-[17rem] @min-[60rem]:h-auto @min-[60rem]:min-h-0 @min-[60rem]:flex-1" : "h-[17rem]";
  const dayTable = <Part spec={days} rows={data.backup_days} may={may} height={tall} />;
  const total = (children?: ReactNode) => (
    <div className="shrink-0 rounded border border-bd-soft p-3">
      <div className="flex items-start gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-3" data-field="last-30-days">
            <h2 className="text-sm font-medium">{t("sessions.month")}</h2><span className="text-xl font-medium">{format.size(month.bytes)}</span>
            <span className="text-xs text-muted">{t("filesOnly", { count: month.files, n: format.count(month.files) })}</span>
          </div>
          <p className="mt-1 text-[0.6875rem] text-muted">{t("sessions.monthNote")}</p>
        </div>
        {/* On a phone the tables stand under each other either way. */}
        <span className="phone:hidden">
          <Segments tall label={t("sessions.layout")} data-testid="bz-sessions-layout" value={layout} onChoose={(id) => void savePrefs({ bz_sessions_layout: id }).catch(notifyFailure)}
            choices={[{ id: "stacked", label: <><Rows size={14} />{t("sessions.stacked")}</> }, { id: "beside", label: <><Columns size={14} />{t("sessions.beside")}</> }]} />
        </span>
      </div>
      {children}
    </div>
  );
  const parts = [
    ...(beside ? [<div key="days" className="flex min-h-0 flex-col gap-1"><Heading title={t("sessions.days")} />{dayTable}</div>] : []),
    <div key="runs" className="flex min-h-0 shrink-0 flex-col gap-1"><Heading className="gap-x-1" title={t("sessions.runs")} note={t("sessions.runsNote")} /><Part spec={runs} rows={data.runs} may={may} height={beside ? tall : "h-[15rem]"} /></div>,
    <div key="uploads" className="flex min-h-0 shrink-0 flex-col gap-1"><Heading className="gap-x-1" title={t("sessions.uploads")} note={t("sessions.uploadsNote")} /><Part spec={uploads} rows={data.uploads} may={may} height={tall} /></div>,
  ];
  return (
    <Page className="@container">
      {beside ? total() : total(<div className="mt-2">{dayTable}</div>)}
      {beside ? <div className="grid min-h-[20rem] flex-1 shrink-0 gap-3 @min-[60rem]:shrink @min-[60rem]:grid-cols-3">{parts}</div> : parts}
      {deletions.length > 0 && (
        <div className="shrink-0" data-testid="bz-deletions">
          <h2 className="mb-1 text-sm font-medium text-danger">{t("sessions.deletions")} <span className="text-xs font-normal text-muted">{t("sessions.deletionsNote")}</span></h2>
          <ul className="rounded border border-danger-bd text-xs">
            {deletions.map((d) => (
              <li key={`${d.ts} ${d.detail}`} className="flex items-center gap-2 border-b border-bd-soft px-2 py-0.5 last:border-b-0">
                <span className="w-44 shrink-0 text-muted">{format.time(d.ts.replace(" ", "T"), true).shown}</span>
                <span className="shrink-0 tabular-nums">{format.size(d.bytes ?? 0)}</span><span className="break-all text-danger" translate="no">{d.detail}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </Page>
  );
}
