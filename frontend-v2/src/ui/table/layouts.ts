import { queryOptions, useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { notifyFailure } from "@/ui/notice";
import { fromClassic, HAVE_CLASSIC } from "./classic";
import type { SavedLayout, TimeAs } from "./columns";

// The classic page saves its own layouts, in the table library's format, under the plain names.
const nameOf = (table: string) => `new:${table}`;
const NONE: SavedLayout = { version: 1 };
const FRESH: SavedLayout = { version: 1, fresh: true };
type Layouts = Readonly<Record<string, SavedLayout | null>>;

/** Worked out once for each set of saved layouts, so a table always gets the same object. */
const worked = new WeakMap<Layouts, Map<string, SavedLayout>>();
/** A table's layout: what was chosen here, on top of what was chosen in the classic page. */
function layoutIn(all: Layouts | undefined, table: string): SavedLayout {
  if (!all) return NONE;
  const known = worked.get(all) ?? new Map<string, SavedLayout>();
  worked.set(all, known);
  const before = known.get(table);
  if (before) return before;
  const saved = all[nameOf(table)];
  const own = saved?.version === 1 ? saved : NONE;
  const layout = own.fresh ? own : { ...fromClassic(all, table), ...own };
  known.set(table, layout);
  return layout;
}

export const layoutsQuery = queryOptions({
  queryKey: appKey("tables"),
  queryFn: ({ signal }) => api.get("/api/settings/tables", { signal }) as Promise<Record<string, SavedLayout | null>>,
  staleTime: Infinity,
});

// A layout changed in one window is applied in the others at once.
const windows = new BroadcastChannel("kl-table-layouts");
const keep = (name: string, layout: SavedLayout | null) =>
  queryClient.setQueryData(layoutsQuery.queryKey, (all) => ({ ...all, [name]: layout }));
windows.addEventListener("message", (e: MessageEvent<{ name: string; layout: SavedLayout | null }>) => keep(e.data.name, e.data.layout));

const ALIGN = { left: "start", center: "center", right: "end" } as const;

/** The alignment every table starts from (Settings > Appearance). */
export function useAppAlign(): "auto" | "start" | "center" | "end" {
  const { data } = useQuery({ ...appQuery, select: (s) => s.settings.kopialens?.table_align });
  return ALIGN[data as keyof typeof ALIGN] ?? "auto";
}

/** A table's saved layout as it is now, for something that happens on a click. */
export const layoutNow = (table: string): SavedLayout => layoutIn(queryClient.getQueryData(layoutsQuery.queryKey), table);

const saving = new Map<string, ReturnType<typeof setTimeout>>();

const saveFresh = (name: string) => api.post("/api/settings/table", { id: name, config: FRESH });
function showFresh(name: string): void {
  clearTimeout(saving.get(name));
  keep(name, FRESH);
  windows.postMessage({ name, layout: FRESH });
}

/** Back to how the table comes. */
export function resetLayout(table: string): void {
  showFresh(nameOf(table));
  saveFresh(nameOf(table)).catch(notifyFailure);
}

const tablesIn = (all: Layouts | undefined): string[] =>
  [...new Set([...Object.keys(all ?? {}).filter((key) => key.startsWith(nameOf(""))).map((key) => key.slice(nameOf("").length)), ...HAVE_CLASSIC])];

/** The tables somebody changed anything about, here or in the classic page. */
export function useArranged(): string[] {
  const { data } = useQuery(layoutsQuery);
  const isChoice = ([part, value]: [string, unknown]) => part !== "version" && part !== "fresh" && value !== undefined && (typeof value !== "object" || value === null || Object.keys(value).length > 0);
  return tablesIn(data).filter((table) => Object.entries(layoutIn(data, table)).some(isChoice));
}

/** Several tables back to how they come. They only change on screen once every one is saved. */
export async function resetLayouts(tables: readonly string[]): Promise<void> {
  const names = tables.map(nameOf);
  for (const name of names) clearTimeout(saving.get(name));
  await Promise.all(names.map(saveFresh));
  names.forEach(showFresh);
}

function changeLayout(table: string, part: Partial<SavedLayout>): void {
  const name = nameOf(table);
  const next: SavedLayout = { ...layoutNow(table), ...part };
  keep(name, next);
  clearTimeout(saving.get(name));
  // A drag reports every step; what counts is where it ends.
  saving.set(name, setTimeout(() => {
    windows.postMessage({ name, layout: next });
    api.post("/api/settings/table", { id: name, config: next }).catch(notifyFailure);
  }, 400));
}

export function useLayout(table: string): [SavedLayout, (change: Partial<SavedLayout>) => void] {
  const { data } = useQuery(layoutsQuery);
  return [layoutIn(data, table), (part) => changeLayout(table, part)];
}

/** What is kept of something that isn't a table, made anew from what it is. */
type Remake<Layout> = (now: Layout | null) => Layout | null;
const readKept = <Layout,>(saved: SavedLayout | null | undefined): Layout | null => (saved?.version === 1 ? saved as unknown as Layout : null);

const turns = new Map<string, { last: Promise<void>; waiting: number }>();
/** One change after another, each on top of what is saved by then: another window or device may have changed it too. */
function saveKept<Layout>(key: string, remake: Remake<Layout>): Promise<void> {
  const turn = turns.get(key) ?? { last: Promise.resolve(), waiting: 0 };
  turns.set(key, turn);
  turn.waiting += 1;
  const mine = turn.last.then(async () => {
    try {
      const saved = await api.get("/api/settings/tables") as Record<string, SavedLayout | null>;
      const layout = remake(readKept<Layout>(saved[key])) as SavedLayout | null;
      await api.post("/api/settings/table", { id: key, config: layout });
      if (turn.waiting === 1) keep(key, layout);
      windows.postMessage({ name: key, layout });
    } finally {
      turn.waiting -= 1;
    }
  });
  turn.last = mine.catch(() => undefined);
  return mine;
}

const keptAs = (name: string) => `cards:${name}`;
/** Keeps it before anything shows it. */
export const keepLayout = <Layout extends { version: 1 }>(name: string, layout: Layout): Promise<void> => saveKept<Layout>(keptAs(name), () => layout);

/** The layout of something that isn't a table, such as a page of cards, kept in the same place. Null: as it comes. */
export function useKeptLayout<Layout extends { version: 1 }>(name: string): [Layout | null, (remake: Remake<Layout>) => void] {
  const key = keptAs(name);
  const { data } = useQuery({ ...layoutsQuery, select: (all) => all[key] });
  const change = (remake: Remake<Layout>) => {
    queryClient.setQueryData(layoutsQuery.queryKey, (all) => ({ ...all, [key]: remake(readKept<Layout>(all?.[key])) as SavedLayout | null }));
    saveKept(key, remake).catch(notifyFailure);
  };
  return [readKept<Layout>(data), change];
}

export interface OwnTimes { table: string; column: string; name: string; as: TimeAs }
/** Every column, of all tables, that writes its times its own way. */
export function useOwnTimes(): OwnTimes[] {
  const { data } = useQuery(layoutsQuery);
  return tablesIn(data).flatMap((table) => {
    const { times = {}, timeNames } = layoutIn(data, table);
    return Object.entries(times).map(([column, as]) => ({ table, column, name: timeNames?.[column] ?? column, as }));
  });
}
/** Lets columns follow the app's way again. */
export function forgetTimes(those: readonly OwnTimes[]): void {
  for (const table of new Set(those.map((o) => o.table))) {
    const gone = new Set(those.filter((o) => o.table === table).map((o) => o.column));
    changeLayout(table, { times: Object.fromEntries(Object.entries(layoutNow(table).times ?? {}).filter(([column]) => !gone.has(column))) });
  }
}
