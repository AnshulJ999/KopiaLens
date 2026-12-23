import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { type DeleteJob, useDryRun } from "@/panels/dryRun/useDryRun";
import type { Deletion } from "./deletion";
import type { Fact } from "./parts";

export interface PickedFile { source: string; full_path: string }
export type MatchBy = "object-id" | "filename";
export type FilesPlan = Extract<Answer<"/api/delete/plan", "post">, { method: "remove" }>;
export type SnapshotsPlan = Extract<Answer<"/api/delete/plan", "post">, { method: "snapshots" }>;

export interface FilesOptions {
  /** Takes the files out of their snapshots, or deletes every snapshot that holds them. */
  method?: "remove" | "snapshots";
  by?: MatchBy;
  /** In every backup that has them, or the same content. */
  every?: boolean;
  /** With `snapshots`: also the ones that hold identical copies. */
  copies?: boolean;
}

interface Choice { method: "remove" | "snapshots"; by: MatchBy; copies: boolean; sources: string[] | null }

const planQuery = (repo: string, files: readonly PickedFile[], choice: Choice) => queryOptions({
  queryKey: repoKey("snapshots", repo, "delete-plan", files, choice),
  queryFn: ({ signal }) => api.post("/api/delete/plan", { repo, files: [...files], ...choice }, { signal }),
  staleTime: 0,
  placeholderData: keepPreviousData,
});
/** What it frees, over every match, and what the other way of matching would. */
const statsQuery = (repo: string, files: readonly PickedFile[], { by, sources }: Choice) => queryOptions({
  queryKey: repoKey("snapshots", repo, "delete-stats", files, by, sources),
  queryFn: ({ signal }) => api.post("/api/delete/stats", { repo, files: [...files], method: "remove", by, sources }, { signal }),
});
/** Every match, where the plan lists the first ones. */
export const allMatches = async (repo: string, files: readonly PickedFile[], choice: Choice) => {
  const whole = await api.post("/api/delete/plan", { repo, files: [...files], ...choice, list_cap: 1_000_000 });
  return whole.method === "remove" ? whole.matches : [];
};

/** Deleting picked files: which ways there are, and what each would take. `on` false: not asked yet. */
export function useFilesDelete(repo: string, files: readonly PickedFile[], options: FilesOptions = {}, on = true) {
  const { t } = useTranslation(["remove", "table"]);
  const sourceName = useSourceName(repo);
  const [method, setMethod] = useState(options.method ?? "remove");
  const [by, setBy] = useState<MatchBy>(options.by ?? "object-id");
  const [copies, setCopies] = useState(!!options.copies);
  const [every, setEvery] = useState(!!options.every);
  const [ticked, setTicked] = useState<string[] | null>(null);

  // The first answer names every backup there is to choose from.
  const first = useQuery({ ...planQuery(repo, files, { method, by, copies, sources: null }), enabled: on });
  const candidates = first.data?.candidates ?? [];
  const sources = every && candidates.length ? candidates.toSorted() : ticked;
  const choice: Choice = { method, by, copies, sources };
  const query = useQuery({ ...planQuery(repo, files, choice), enabled: on && (!every || !!first.data) });
  const plan = query.data?.method === method ? query.data : undefined;
  const removal = plan?.method === "remove" ? plan : undefined;
  const snapshots = plan?.method === "snapshots" ? plan : undefined;
  const settled = !!plan && !query.isPlaceholderData && !query.isFetching && !query.error;
  const stats = useQuery({ ...statsQuery(repo, files, choice), enabled: settled && !!removal?.matches.length });

  const scope = removal ? removal.scope : [...new Set(snapshots?.snapshots.map((s) => s.source))];
  const count = removal ? removal.match_total : snapshots?.snapshots.length ?? 0;
  const ready = settled && count > 0 && !snapshots?.capped;
  const ids = snapshots?.snapshots.map((s) => s.snapshot_id) ?? [];
  const job: DeleteJob | null = !ready ? null
    : removal ? { kind: "remove_files", params: { form: "files", files, by, sources: removal.scope } } : { kind: "snapshot_delete", params: { snapshot_ids: ids } };
  const dry = useDryRun(repo, JSON.stringify([files, choice]));

  const [one] = files;
  const single = files.length === 1 && one;
  const label = single ? nameOf(one.full_path) : t("files", { count: files.length });
  const action = !plan ? t("delete") : removal ? t("removeFrom", { files: t("files", { count }), sources: t("sources", { count: scope.length }) }) : t("deleteSnapshots", { count });

  const facts = (): Fact[] => {
    const names: Fact = [t("facts.sources"), scope.map(sourceName).join(", ")];
    if (removal) {
      return [
        [t("facts.match"), by === "filename" ? t("facts.byName", { names: removal.names.join(", ") }) : t("facts.byContent")],
        names,
        [t("facts.removes"), [t("paths", { count: removal.match_total }), removal.other_count ? t("facts.notPicked", { count: removal.other_count }) : ""].filter(Boolean).join(" · ")],
        ...(stats.data ? [[t("reclaimable"), t("afterMaintenance", { size: format.size(stats.data.freeable) })] as const] : []),
        ...(stats.data?.kept_count ? [[t("facts.stays"), t("facts.keptBy", { size: format.size(stats.data.kept ?? 0), count: stats.data.kept_count })] as const] : []),
      ];
    }
    const [newest, oldest] = [snapshots?.snapshots[0], snapshots?.snapshots.at(-1)];
    return [
      names,
      [t("facts.snapshots"), newest && oldest ? t("facts.span", { count, from: format.day(oldest.start_time), to: format.day(newest.start_time) }) : String(count)],
      ...(snapshots && (snapshots.pinned_count || snapshots.retained_count) ? [[t("facts.kept"), t("facts.keptAs", { pinned: snapshots.pinned_count, retained: snapshots.retained_count })] as const] : []),
    ];
  };
  const callout = (): string => {
    if (method === "snapshots") return t("everyOtherFile");
    const others = removal?.other_count ?? 0;
    if (!others) return "";
    if (by === "filename") return t("others.name", { count: others });
    return t(removal?.matches.every((m) => !m.size) ? "others.empty" : "others.content", { count: others });
  };

  const deletion: Deletion = {
    job, dry, sources: scope, facts: facts(), callout: callout(), command: plan?.command ?? "", feature: method === "snapshots" ? "purge" : "remove",
    what: [t("facts.file", { count: files.length }), single ? one.full_path : t("facts.picked", { count: files.length })],
    label: `${label} · ${action.toLowerCase()}`, name: label, again: () => void query.refetch(),
  };
  return {
    ...deletion, repo, files, method, by, copies, every, candidates, plan, removal, snapshots, stats: stats.data, statsWorking: stats.isFetching, action, title: label, choice,
    waiting: query.isPlaceholderData || query.isFetching, error: query.error ?? first.error,
    // Another way of deleting has other backups to choose from.
    setMethod: (next: "remove" | "snapshots") => { setMethod(next); setTicked(null); setEvery(false); },
    setBy: (next: MatchBy) => { setBy(next); setTicked(null); setEvery(false); },
    setCopies: (next: boolean) => { setCopies(next); setTicked(null); },
    setEvery: (next: boolean) => { if (!next) setTicked(candidates.toSorted()); setEvery(next); },
    tick: (source: string) => {
      const now = new Set(removal?.scope ?? snapshots?.scope);
      if (!now.delete(source)) now.add(source);
      if (now.size) setTicked([...now].toSorted());
    },
    isTicked: (source: string) => !!(removal ?? snapshots)?.scope.includes(source),
    holds: (source: string) => !!plan?.holders.includes(source),
  };
}
export type FilesDelete = ReturnType<typeof useFilesDelete>;
