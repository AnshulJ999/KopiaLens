import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useVolumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { cn } from "@/ui/cn";
import { Table } from "@/ui/table/Table";
import { TableBox } from "@/ui/table/TableBox";
import { ViewError } from "@/ui/ViewError";
import { drivesTable } from "./drives";
import { CATEGORIES, endingsOf } from "./categories";
import { Figures, Heading, Page } from "./parts";
import { showChurn, showInSearch } from "./places";
import { type ChurnRow, churnQuery, overviewQuery, type Stats, statsQuery } from "./queries";

const CARD = "rounded border border-bd bg-surface p-3 text-[0.75rem]";
const LINE = "flex w-full items-center gap-2 border-t border-bd-soft text-left touch:py-2";
const SHOWN = 10;

function RecentFolders({ repo, rows }: { repo: string; rows: readonly ChurnRow[] }) {
  const { t } = useTranslation("backblaze");
  return (
    <div className={CARD}>
      <div className="mb-1 flex items-center gap-2"><h2 className="text-sm font-medium">{t("dashboard.recent")}</h2>
        <button type="button" className="tap ml-auto text-link hover:underline" onClick={() => showChurn(repo)}>{t("dashboard.fullChurn")}</button></div>
      {rows.map((r) => (
        <div key={r.folder} className={cn(LINE, "py-0.5")}>
          <span className="w-16 shrink-0 text-right text-muted tabular-nums">{format.count(r.count)}</span>
          <span className="w-12 shrink-0 text-right text-warn tabular-nums">{format.fixed(r.pct, 1)}%</span>
          <span className="min-w-0 flex-1 break-all" translate="no">{r.folder}</span>
          <span className={cn("shrink-0 text-[0.625rem]", r.status === "active" ? "text-ok" : "text-muted")}>{t(`churn.status.${r.status}`)}</span>
        </div>
      ))}
    </div>
  );
}

/** Backblaze's own grouping of files. A click searches for the kinds of file in it. `close`: as tall as the drives beside it. */
function Categories({ repo, close, stats: { filestats } }: { repo: string; close: boolean; stats: Stats }) {
  const { t } = useTranslation("backblaze");
  return (
    <div className={CARD}>
      <h2 className="mb-1 text-sm font-medium">{t("dashboard.categories")}</h2>
      {CATEGORIES.flatMap((id) => {
        const found = filestats[id];
        return found ? (
          <button key={id} type="button" data-field={`category-${id}`} title={t("categories.tip", { what: t(`categories.about.${id}`) })}
            onClick={() => showInSearch(repo, "", endingsOf(id))} className={cn(LINE, "rounded px-1 hover:bg-hover", !close && "py-0.5")}>
            <span className="w-28 text-link">{t(`categories.names.${id}`)}</span>
            <span className="w-20 text-right text-muted tabular-nums">{format.count(found.num)}</span>
            <span className="ml-auto tabular-nums">{format.size(found.bytes)}</span>
          </button>
        ) : [];
      })}
    </div>
  );
}

export function Dashboard({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const overview = useTabQuery(overviewQuery(repo));
  const { data: stats } = useTabQuery(statsQuery(repo));
  const { data: churn } = useTabQuery(churnQuery(repo, { top: 40, depth: 2, collapse: true }));
  const spec = useMemo(() => drivesTable(repo, volumes), [repo, volumes]);
  const beside = useDesign<"today" | "beside">("bzdashboard", "today") === "beside";
  if (!overview.data) return overview.error ? <ViewError title={t("failed")} error={overview.error} onRetry={() => void overview.refetch()} /> : null;
  const { rows } = overview.data;
  const none = t("none");
  const figures = [
    { id: "files", name: t("dashboard.files"), tip: t("dashboard.filesTip"), value: stats ? format.count(stats.grand_files) : none },
    { id: "size", name: t("dashboard.size"), tip: t("dashboard.sizeTip"), value: stats ? format.size(stats.grand_bytes) : none },
    { id: "remaining", name: t("dashboard.remaining"), tip: t("dashboard.remainingTip"), warn: true,
      value: stats?.remaining ? format.count(Number(stats.remaining.remaining_files ?? 0)) : none },
    { id: "ids", name: t("dashboard.ids"), tip: t("dashboard.idsTip"), value: typeof stats?.fileids_total === "number" ? format.count(stats.fileids_total) : none },
    { id: "churn", name: t("dashboard.churn"), tip: t("dashboard.churnTip"), value: churn ? format.count(churn.total_recent) : none },
  ];
  // Folders that are gone say nothing about what is being backed up now.
  const recent = (churn?.rows ?? []).filter((r) => r.status !== "gone").slice(0, SHOWN);
  const drives = (
    <div className="flex min-w-0 flex-col gap-3">
      <Heading title={t("dashboard.drives")} note={<><span className="phone:hidden">{t("dashboard.browseNote")} · </span>{t("dashboard.diffNote")}</>}>
        {!volumes.here && volumes.computer && <span className="ml-auto text-xs text-muted" data-testid="bz-computer">{t("dashboard.computer", { computer: volumes.computer })}</span>}
      </Heading>
      <TableBox rows={rows.length} least={beside ? 0 : 16}><Table spec={spec} rows={rows} may={may} /></TableBox>
    </div>
  );
  const categories = stats && <Categories repo={repo} stats={stats} close={beside} />;
  return (
    <Page className="@container">
      <Figures of={figures} className="grid-cols-2 @min-[40rem]:grid-cols-3 @min-[60rem]:grid-cols-5" />
      {beside ? (
        <>
          <div className="grid shrink-0 gap-3 @min-[60rem]:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">{drives}{categories}</div>
          <RecentFolders repo={repo} rows={recent} />
        </>
      ) : (
        <>
          {drives}
          <div className="grid shrink-0 gap-3 @min-[60rem]:grid-cols-2"><RecentFolders repo={repo} rows={recent} />{categories}</div>
        </>
      )}
    </Page>
  );
}
