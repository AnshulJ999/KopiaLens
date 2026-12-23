import { queryOptions, useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import type { SavedLayout, TimeAs } from "./columns";

// The classic page saves its own layouts, in the table library's format, under the plain names.
const nameOf = (table: string) => `new:${table}`;
const NONE: SavedLayout = { version: 1 };

export const layoutsQuery = queryOptions({
  queryKey: appKey("tables"),
  queryFn: ({ signal }) => api.get("/api/settings/tables", { signal }) as Promise<Record<string, SavedLayout | null>>,
  staleTime: Infinity,
});

// A layout changed in one window is applied in the others at once.
const windows = new BroadcastChannel("kl-table-layouts");
const keep = (name: string, layout: SavedLayout) =>
  queryClient.setQueryData(layoutsQuery.queryKey, (all) => ({ ...all, [name]: layout }));
windows.addEventListener("message", (e: MessageEvent<{ name: string; layout: SavedLayout }>) => keep(e.data.name, e.data.layout));

const ALIGN = { left: "start", center: "center", right: "end" } as const;

/** The alignment every table starts from (Settings > Appearance). */
export function useAppAlign(): "auto" | "start" | "center" | "end" {
  const { data } = useQuery({ ...appQuery, select: (s) => s.settings.kopialens?.table_align });
  return ALIGN[data as keyof typeof ALIGN] ?? "auto";
}

/** A table's saved layout as it is now, for something that happens on a click. */
export function layoutNow(table: string): SavedLayout {
  const saved = queryClient.getQueryData(layoutsQuery.queryKey)?.[nameOf(table)];
  return saved?.version === 1 ? saved : NONE;
}

const saving = new Map<string, ReturnType<typeof setTimeout>>();

/** Back to how the table comes. */
export function resetLayout(table: string): void {
  const name = nameOf(table);
  clearTimeout(saving.get(name));
  keep(name, NONE);
  windows.postMessage({ name, layout: NONE });
  void api.post("/api/settings/table", { id: name, config: null });
}

function changeLayout(table: string, part: Partial<SavedLayout>): void {
  const name = nameOf(table);
  const next: SavedLayout = { ...layoutNow(table), ...part };
  keep(name, next);
  clearTimeout(saving.get(name));
  // A drag reports every step; what counts is where it ends.
  saving.set(name, setTimeout(() => {
    windows.postMessage({ name, layout: next });
    void api.post("/api/settings/table", { id: name, config: next });
  }, 400));
}

export function useLayout(table: string): [SavedLayout, (change: Partial<SavedLayout>) => void] {
  const { data } = useQuery(layoutsQuery);
  const saved = data?.[nameOf(table)];
  return [saved?.version === 1 ? saved : NONE, (part) => changeLayout(table, part)];
}

export interface OwnTimes { table: string; column: string; name: string; as: TimeAs }
/** Every column, of all tables, that writes its times its own way. */
export function useOwnTimes(): OwnTimes[] {
  const { data } = useQuery(layoutsQuery);
  return Object.entries(data ?? {}).flatMap(([key, layout]) => (key.startsWith(nameOf("")) && layout?.version === 1
    ? Object.entries(layout.times ?? {}).map(([column, as]) => ({ table: key.slice(nameOf("").length), column, name: layout.timeNames?.[column] ?? column, as })) : []));
}
/** Lets columns follow the app's way again. */
export function forgetTimes(those: readonly OwnTimes[]): void {
  for (const table of new Set(those.map((o) => o.table))) {
    const gone = new Set(those.filter((o) => o.table === table).map((o) => o.column));
    changeLayout(table, { times: Object.fromEntries(Object.entries(layoutNow(table).times ?? {}).filter(([column]) => !gone.has(column))) });
  }
}
