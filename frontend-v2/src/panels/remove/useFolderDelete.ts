import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { useDryRun } from "@/panels/dryRun/useDryRun";
import type { Deletion } from "./deletion";
import type { Fact } from "./parts";
import type { MatchBy } from "./useFilesDelete";

export type FolderPlan = Answer<"/api/actions/remove-plan", "post">;

/** What a delete is about: a folder, several things, or everything a search matches. */
export interface Scope {
  /** One folder; `source` null for every backup that has it. */
  prefix?: string;
  source?: string | null;
  parts?: { source: string | null; prefix: string; folder: boolean }[];
  /** The filters of the screen it was opened from. */
  filters?: {
    query?: string; words?: string; ext?: string | null; ext_exclude?: string | null; deleted_only?: boolean; over_gb?: number; min_gb?: number; max_gb?: number;
    min_versions?: number; shared_min?: number; date_from?: string | null; date_to?: string | null; first_from?: string | null;
  };
}

/** Working out what a very large delete frees takes long, so there it waits for a click. */
const FREES_BY_ITSELF = 200_000;

interface Choice { by: MatchBy; all_versions: boolean; everywhere: boolean; cap?: number }
type Body = { repo: string; source?: string | null; prefix?: string; parts?: { source: string | null; prefix: string }[] } & NonNullable<Scope["filters"]> & Choice;

const planQuery = (body: Body) => queryOptions({
  queryKey: repoKey("snapshots", body.repo, "remove-plan", body),
  queryFn: ({ signal }) => api.post("/api/actions/remove-plan", body, { signal }),
  staleTime: 0,
  placeholderData: keepPreviousData,
});
const freesQuery = (body: Body) => queryOptions({
  queryKey: repoKey("snapshots", body.repo, "remove-detail", body),
  queryFn: ({ signal }) => api.post("/api/actions/remove-detail", body, { signal }),
});

/** Every file outside the plan that goes with it: the same name, or the same content at another path. */
export async function allExtras(body: Body, kind: "filename" | "content") {
  const whole = await api.post("/api/actions/remove-plan", { ...body, extra_cap: 1_000_000 });
  return (kind === "filename" ? whole.filename_extra : whole.content_extra) ?? [];
}

/** Deleting folders, or everything that matches a search. `on` false: not asked yet. */
export function useFolderDelete(repo: string, scope: Scope, on = true) {
  const { t } = useTranslation("remove");
  const sourceName = useSourceName(repo);
  const { prefix, parts, source = null, filters } = scope;
  const [by, setBy] = useState<MatchBy>("object-id");
  // A folder that was deleted would still be there in its older versions.
  const [allVersions, setAllVersions] = useState(prefix !== undefined || !!parts);
  const [everywhere, setEverywhere] = useState(false);
  const [largest, setLargest] = useState(0);
  const body: Body = {
    repo, ...(parts ? { parts: parts.map((p) => ({ source: p.source, prefix: p.prefix })) } : { source, ...(prefix !== undefined && { prefix }) }), ...filters,
    by, all_versions: allVersions, everywhere, ...(largest && { cap: largest }),
  };
  const query = useQuery({ ...planQuery(body), enabled: on });
  const { data: plan } = query;
  const settled = !!plan && !query.isPlaceholderData && !query.isFetching && !query.error;
  const about = JSON.stringify(body);
  const [askedFor, setAskedFor] = useState("");
  const wants = askedFor === about || (plan?.file_count ?? 0) <= FREES_BY_ITSELF;
  const detail = useQuery({ ...freesQuery(body), enabled: settled && plan.file_count > 0 && wants });
  const frees = detail.data?.found === false ? undefined : detail.data;
  const dry = useDryRun(repo, about);

  // A delete by name takes every file with these names, whatever version.
  const byName = by === "filename";
  const everyVersion = allVersions || byName;
  const extra = (byName ? plan?.filename_extra_count : plan?.content_extra_count) ?? 0;
  const files = (plan?.file_count ?? 0) + extra;
  const folders = parts?.filter((p) => p.folder).length ?? 0;
  const picked = [folders && t("folders", { count: folders, shown: format.count(folders) }), parts && parts.length > folders && t("files", { count: parts.length - folders })].filter(Boolean).join(` ${t("and")} `);
  const name = parts ? picked : prefix === undefined ? t("what.search", { text: filters?.query || "" }).trim()
    : t(source ? "what.folderIn" : "what.folderAll", { path: prefix, source: source ? sourceName(source) : "" });
  const filesLine = extra
    ? t(byName ? "split.name" : "split.content", { count: extra, here: format.count(plan?.file_count ?? 0), extra: format.count(extra) }) : t("files", { count: files });
  const share = plan?.capped && plan.total_physical ? Math.round((plan.physical / plan.total_physical) * 100) : null;
  const action = !plan ? t("delete") : everywhere ? t("removeEverywhere", { files: t("files", { count: files }) }) : t("removeFrom", { files: t("files", { count: files }), sources: t("sources", { count: plan?.sources_scope.length ?? 0 }) });
  const physical = (plan?.physical ?? 0) + (byName ? plan?.filename_extra_physical ?? 0 : 0);

  const deletion: Deletion = {
    job: settled && plan.file_count > 0 ? { kind: "remove_files", params: { ...body, form: "plan", plan_token: plan.plan_token } } : null,
    dry, sources: plan?.sources_scope ?? [], command: plan?.commit ?? "", feature: "remove", label: name, name,
    what: [t("facts.what"), name],
    facts: [
      [t("facts.files"), [filesLine, t(everyVersion ? "everyVersion" : "newestOnly"), share !== null && t("shareOfMatch", { percent: share })].filter(Boolean).join(" · ")],
      [t("facts.match"), byName ? t("facts.byNames", { count: plan?.name_count ?? 0 }) : t("match.content")],
      [t("facts.sources"), everywhere ? t("in.whole") : (plan?.sources_scope ?? []).map(sourceName).join(", ")],
      [t("reclaimable"), frees?.freeable === undefined ? t("storedNow", { size: format.size(physical) }) : t(frees.capped ? "atLeastAfter" : "afterMaintenance", { size: format.size(frees.freeable) })],
      ...(byName && frees?.kept_count ? [[t("facts.stays"), t("facts.keptBy", { size: format.size(frees.kept ?? 0), count: frees.kept_count })] as const] : []),
    ] satisfies Fact[],
    callout: everywhere ? t("wholeRepo") : byName ? t("everyName") : extra ? t("copiesGo") : "",
    // The list it was worked out for is no longer valid: a fresh one, to be looked at again.
    again: () => void query.refetch(),
  };
  return {
    ...deletion, repo, scope, body, plan, by, everyVersion, byName, everywhere, largest, frees, freesWorking: detail.isFetching, extra, filesTotal: files, physical, share, action, picked,
    title: parts ? t("title.files", { what: picked }) : prefix === undefined ? t("title.search") : t("title.folder", { name: nameOf(prefix) || prefix }),
    waiting: query.isPlaceholderData || query.isFetching, error: query.error,
    setBy, setAllVersions, setEverywhere, setLargest, askFrees: () => setAskedFor(about),
  };
}
export type FolderDelete = ReturnType<typeof useFolderDelete>;
