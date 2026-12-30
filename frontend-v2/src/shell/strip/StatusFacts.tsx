import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { Freshness } from "@/data/freshness";
import { keptStatsQuery } from "@/data/stats";
import * as format from "@/format/format";
import { statsQuery as backblazeQuery } from "@/screens/backblaze/queries";
import { dashboardQuery } from "@/screens/dashboard/data";
import { lastWhole } from "@/screens/dashboard/stopped";
import { cn } from "@/ui/cn";

interface Fact { name: string; value: string | null | undefined; tip?: string; isTight?: boolean }
/** A drive with less of its room left than this is nearly full. */
const TIGHT = 0.05;

/** One fact in a line. Undefined: it is on its way, and its line stands there already. Null: nobody knows, so there is no line. */
const Lines = ({ of }: { of: readonly Fact[] }) => (
  <dl className="mt-2 space-y-1 border-t border-bd-soft pt-2 text-xs" data-testid="status-facts">
    {of.map(({ name, value, tip, isTight }) => value !== null && (
      <div key={name} className="flex gap-3"><dt className="w-28 shrink-0 text-muted">{name}</dt><dd title={tip} className={cn("min-w-0 flex-1 tabular-nums", value === undefined && "text-muted", isTight && "text-warn")}>{value ?? "…"}</dd></div>
    ))}
  </dl>
);

function OfKopia({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const { data: sources, isError: noSources } = useQuery(dashboardQuery(repo));
  const { data: stats, isError: noStats } = useQuery({ ...keptStatsQuery(repo), select: (s) => s.parsed });
  const last = sources?.rows.map((r) => lastWhole(r) ?? "").reduce((a, b) => (a && (!b || format.toDate(a) > format.toDate(b)) ? a : b), "");
  const { available: free, capacity: all, maintenance } = stats ?? {};
  const full = maintenance?.last_full;
  const none = (failed: boolean) => (failed ? null : undefined);
  return (
    <Lines of={[
      { name: t("status.last"), value: last === undefined ? none(noSources) : last ? format.ago(last) : t("status.never"), ...(last && { tip: format.moment(last) }) },
      { name: t("status.holds"), value: sources ? t("status.holdsIn", { count: sources.rows.length, size: format.size(sources.union_total) }) : none(noSources) },
      { name: t("status.free"), value: !stats ? none(noStats) : all && typeof free === "number" ? t("status.freeOf", { free: format.size(free), all: format.size(all) }) : null, isTight: !!all && typeof free === "number" && free / all < TIGHT },
      { name: t("status.full"), value: !stats ? none(noStats) : !maintenance ? null : full ? format.ago(full) : t("status.never"), ...(full && { tip: format.moment(full) }) },
    ]} />
  );
}

function OfBackblaze({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const { data, isError } = useQuery(backblazeQuery(repo));
  const last = Number(data?.last_completed.gmt_millis ?? 0) / 1000;
  const none = isError ? null : undefined;
  return (
    <Lines of={[
      { name: t("status.last"), value: data ? last ? format.ago(last) : t("status.never") : none, ...(last && { tip: format.moment(last) }) },
      { name: t("status.holds"), value: data ? format.size(data.grand_bytes) : none },
    ]} />
  );
}

/** What is worth knowing about a repository at a glance, for the pop-up of its chip. */
export const StatusFacts = ({ f }: { f: Freshness }) => (f.kind === "backblaze" ? <OfBackblaze repo={f.repo} /> : <OfKopia repo={f.repo} />);
