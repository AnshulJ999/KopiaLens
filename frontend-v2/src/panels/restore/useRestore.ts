import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { type Ask, checkQuery, comparedOf, holdersQuery, OPTIONS, type Options, planQuery, presetOf, PRESETS, type RestoreItem, startCheck, stopCheck, type Target } from "./data";

/** A restore being prepared: what goes where, and what that would change. */
export function useRestore(repo: string, wanted: readonly RestoreItem[]) {
  const [mode, setMode] = useState<Target>("folder");
  const [target, setTarget] = useState("");
  const [options, setOptions] = useState<Options>(OPTIONS);
  const [chosen, setChosen] = useState<Readonly<Record<string, string>>>({});
  const [previewed, setPreviewed] = useState("");
  const [check, setCheck] = useState<{ about: string; id: string; error: string } | null>(null);

  const open = [...new Set(wanted.filter((i) => !i.source).map((i) => i.full_path))];
  const holders = useQuery(holdersQuery(repo, open));
  const items = wanted.flatMap((i) => {
    const source = i.source ?? chosen[i.full_path] ?? holders.data?.[i.full_path]?.[0]?.source;
    return source ? [{ ...i, source }] : [];
  });
  const known = open.length === 0 || !!holders.data;
  const ask: Ask = { repo, items, target_mode: mode, target: target.trim(), options };
  const about = JSON.stringify(comparedOf(ask));
  const hasTarget = mode !== "folder" || ask.target !== "";
  // A change to any of this makes it a comparison of something else.
  const wantsPreview = previewed === about && hasTarget;
  const query = useQuery({ ...planQuery(ask, wantsPreview), enabled: known && items.length > 0 });

  // Above 100,000 files the preview compares the first ones; this goes through all of them.
  const mine = check?.about === about ? check : null;
  const checking = useQuery(checkQuery(mine?.id ?? ""));
  const whole = checking.data?.state === "done" ? checking.data.plan ?? undefined : undefined;
  const running = !!mine && !mine.error && (!checking.data || checking.data.state === "running") && !checking.error;
  const id = running ? mine.id : "";
  useEffect(() => (id ? () => { void stopCheck(id); } : undefined), [id]);

  const isCurrent = !!query.data && !query.isPlaceholderData && !query.isFetching;
  const plan = whole ?? query.data;
  const patch = (part: Partial<Options>) => setOptions((o) => ({ ...o, ...part }));
  return {
    repo, wanted, items, ask, mode, target, options, plan, about, hasTarget, setMode, setTarget, patch,
    preset: presetOf(options), setPreset: (name: keyof typeof PRESETS) => patch(PRESETS[name]),
    isPreview: wantsPreview && (isCurrent || !!whole), loading: query.isFetching || (open.length > 0 && holders.isPending),
    error: query.error?.message ?? holders.error?.message ?? "", isMissing: known && items.length === 0,
    preview: () => setPreviewed(about),
    /** Paths several backups have, each with the backups to choose from. */
    choices: open.flatMap((path) => { const list = holders.data?.[path] ?? []; return list.length > 1 ? [{ path, holders: list, source: items.find((i) => i.full_path === path)?.source ?? "" }] : []; }),
    choose: (path: string, source: string) => setChosen((c) => ({ ...c, [path]: source })),
    check: { running, listed: checking.data?.listed ?? 0, error: mine?.error || checking.data?.error || checking.error?.message || "" },
    checkAll: () => {
      setCheck({ about, id: "", error: "" });
      const put = (part: { id?: string; error?: string }) => setCheck((c) => (c?.about === about ? { ...c, ...part } : c));
      startCheck(ask).then((started) => put({ id: started }), (error: Error) => put({ error: error.message }));
    },
    stopChecking: () => setCheck(null),
  };
}
export type Restoring = ReturnType<typeof useRestore>;
