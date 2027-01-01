import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { ownerOf, useOwnerFilter } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { useRefresh } from "@/data/refresh";
import { useTabQuery } from "@/data/tabQuery";
import { useDesign } from "@/look/design";
import { useNewBackupName } from "@/screens/newbackup/open";
import { usePref } from "@/state/prefs";
import { Loading } from "@/ui/Loading";
import { ViewError } from "@/ui/ViewError";
import { notifyFailure } from "@/ui/notice";
import { Table } from "@/ui/table/Table";
import { askAnew, dashboardQuery } from "./data";
import { type OverdueAs, type SourcesView, useRows } from "./rows";
import { StoppedWindow } from "./StoppedWindow";
import { dashboardTable } from "./table";
import { DashboardToolbar } from "./toolbar";

/** Seconds, until the setting is changed. */
const USUALLY = 1800;

export function Dashboard({ repo }: { repo: string }) {
  const { t } = useTranslation(["dashboard", "newbackup"]);
  const newBackup = useNewBackupName();
  const client = useQueryClient();
  const query = dashboardQuery(repo, Number(usePref("dashboard_refresh") ?? USUALLY));
  const { data, error, refetch } = useTabQuery(query);
  const refresh = useMutation({
    mutationFn: () => askAnew(repo),
    onSuccess: (fresh) => client.setQueryData(query.queryKey, fresh),
    onError: notifyFailure,
  });
  useRefresh(async () => client.setQueryData(query.queryKey, await askAnew(repo)));
  const may = usePermissions(repo);
  const owners = useOwnerFilter(repo);
  const rows = useRows(repo, data?.rows, owners);
  const { data: pageSize = "all" } = useTabQuery({ ...appQuery, select: (s) => String(s.settings.kopialens?.dashboard_page_size ?? "all") });
  const oneOwner = new Set(data?.rows.map((r) => ownerOf(r.source))).size < 2;
  const late = useDesign<OverdueAs>("overdue", "word");
  const view: SourcesView = usePref("sources_view") === "simple" ? "simple" : "advanced";
  // A new description builds the table again, so it changes only with what it is made from.
  const spec = useMemo(() => dashboardTable(repo, { pageSize: Number(pageSize) || undefined, oneOwner, late, view }), [repo, pageSize, oneOwner, late, view]);
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : <Loading />;
  return (
    <section className="flex h-full flex-col gap-2">
      <DashboardToolbar repo={repo} view={view} spec={spec} rows={rows} total={data.union_total} owners={owners} pageSize={pageSize} refreshing={refresh.isPending} onRefresh={() => refresh.mutate()} />
      <StoppedWindow />
      <Table spec={spec} rows={rows} may={may} {...(!data.rows.length && { empty: t("dashboard:noBackups", { button: t(newBackup) }) })} />
    </section>
  );
}
