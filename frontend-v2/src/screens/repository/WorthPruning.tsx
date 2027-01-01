import { useState } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import { oldVersionsQuery } from "@/screens/search/data";
import { type OldRow, oldVersionsTable } from "@/screens/search/tables";
import { Button } from "@/ui/Button";
import { Note } from "@/ui/parts";
import type { TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { TableBox } from "@/ui/table/TableBox";

const LISTED = 50;
/** The same list as in Search, without the sources. */
const shortTable: TableSpec<OldRow> = { ...oldVersionsTable, id: "worth-pruning", columns: oldVersionsTable.columns.filter((c) => c.id !== "source") };

/** Old versions that free the most by themselves: the list opens here on demand, and in Search with everything. */
export function WorthPruning({ repo }: { repo: string }) {
  const { t } = useTranslation(["repository", "search"]);
  const [asked, setAsked] = useState(false);
  const may = usePermissions(repo);
  const sourceName = useSourceName(repo);
  const { data, error, isFetching, refetch } = useTabQuery({ ...oldVersionsQuery(repo), enabled: asked });
  const rows = (data?.rows ?? []).slice(0, LISTED).map((r): OldRow => ({ ...r, item: { repo, path: r.full_path, folder: false, source: r.source }, sourceName: sourceName(r.source) }));
  const said = error ? error.message : !data ? t("search:old.looking") : !data.ready ? t("search:old.later") : t("search:old.none");
  return (
    <section className="shrink-0 rounded border border-bd bg-surface p-3" data-testid="worth-pruning">
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="text-sm font-medium">{t("repository:pruning.title")}</h2><Note className="min-w-56 flex-1">{t("repository:pruning.note")}</Note>
        <Button title={t("repository:pruning.inSearchTip")} onClick={() => openTab(repo, "search", { view: "old" })}>{t("repository:pruning.inSearch")}</Button>
        <Button disabled={isFetching} data-testid="find-pruning" onClick={() => (asked ? void refetch() : setAsked(true))}>{t(asked ? "repository:refresh" : "repository:pruning.find")}</Button>
      </div>
      {asked && (rows.length ? <div className="mt-2"><TableBox rows={rows.length} least={5} most={26}><Table spec={shortTable} rows={rows} may={may} waiting={isFetching} /></TableBox></div> : <Note className="mt-2" role={error ? "alert" : undefined}>{said}</Note>)}
    </section>
  );
}
