import { ArrowClockwise } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import { useSearchText } from "@/state/searchText";
import { Help } from "@/ui/Help";
import { LateInput } from "@/ui/parts";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { oldVersionsQuery } from "./data";
import { type OldRow, oldVersionsTable } from "./tables";

/** A ready-made view: old versions of big files, by what each gives back on its own. */
export function OldVersions({ repo, headerOnly, onBack }: { repo: string; headerOnly: boolean; onBack: () => void }) {
  const { t } = useTranslation("search");
  const [text, search] = useSearchText(repo);
  const sourceName = useSourceName(repo);
  const may = usePermissions(repo);
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data, error, isFetching, refetch } = useTabQuery(oldVersionsQuery(repo));
  const wanted = text.trim().toLowerCase();
  const rows = (data?.rows ?? []).filter((r) => !wanted || r.full_path.toLowerCase().includes(wanted))
    .map((r): OldRow => ({ ...r, item: { repo, path: r.full_path, folder: false, source: r.source }, sourceName: sourceName(r.source) }));
  if (error && !data) return <ViewError title={t("old.failed")} error={error} onRetry={() => void refetch()} />;
  const items: ToolItem[] = [
    { id: "title", node: <h2 className="shrink-0 text-sm font-medium">{t("old.title")}</h2> },
    { id: "note", info: t("old.note"), text: t("old.note"), leaves: 1 },
    ...(headerOnly ? [] : [{
      id: "box", least: 8, node: <LateInput type="search" value={text} onCommit={search} placeholder={t("old.filter")} aria-label={t("old.filter")} className="h-(--ctl-h) max-w-[22rem] bg-surface" />,
    }]),
    { id: "count", end: true, info: data ? t("old.count", { count: rows.length }) : "", text: "", leaves: 2 },
    { id: "again", end: true, button: t("old.again"), iconOnly: true, icon: ArrowClockwise, tip: t("old.again"), busy: isFetching, run: () => void refetch() },
    { id: "back", end: true, button: t("old.back"), testId: "search-back", run: onBack },
    { id: "help", end: true, node: <Help docs="search">{t("old.help")}</Help> },
  ];
  const { exportCsv, layout } = tableEntries(oldVersionsTable, rows, { name: t("old.title"), repo: here, about: text.trim() });
  return (
    <section className="flex h-full flex-col gap-2" data-testid="old-versions">
      <Toolbar items={items} menu={[exportCsv, layout]} label={t("toolbar")} />
      <Table spec={oldVersionsTable} rows={rows} may={may} waiting={isFetching && !data} empty={data?.ready === false ? t("old.later") : t("old.none")} />
    </section>
  );
}
