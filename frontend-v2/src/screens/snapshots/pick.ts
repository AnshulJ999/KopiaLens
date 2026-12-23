import { create } from "zustand";
import type { Snapshot } from "@/data/snapshots";
import { i18next } from "@/text/i18n";
import { notify, notifyWarning } from "@/ui/notice";

/** Rows the list should pick, by repository. A new object each time, so asking twice works twice. */
export const usePicks = create<Readonly<Record<string, { ids: readonly string[] }>>>()(() => ({}));

const t = i18next.getFixedT(null, "snapshots");

/** The ones that neither a retention rule nor a pin keeps. */
export function pickUnretained(repo: string, rows: readonly Snapshot[]): void {
  const ids = rows.filter((r) => !r.retention.length && !r.pins?.length).map((r) => r.id);
  usePicks.setState({ [repo]: { ids } });
  if (ids.length) notify(t("select.unretained", { count: ids.length }));
  else notifyWarning(t("select.allKept"));
}

/** Of every set of identical snapshots, the ones between the oldest and the newest. Pinned ones stay; a retention rule doesn't save a copy. */
export function pickDuplicates(repo: string, rows: readonly Snapshot[]): void {
  const sets = new Map<string, Snapshot[]>();
  for (const row of rows) if (row.same) sets.set(row.same, [...(sets.get(row.same) ?? []), row]);
  const between = [...sets.values()].flatMap((set) => set.toSorted((a, b) => a.start_time.localeCompare(b.start_time)).slice(1, -1));
  const ids = between.filter((r) => !r.pins?.length).map((r) => r.id);
  usePicks.setState({ [repo]: { ids } });
  if (ids.length) notify(t("select.duplicates", { count: ids.length }));
  else notifyWarning(t("select.noDuplicates"));
}
