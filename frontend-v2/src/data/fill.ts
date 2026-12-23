import { type QueryKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { isAbort } from "@/api/client";
import { useTabOpen } from "@/shell/tabOpen";
import { FAILED, PENDING } from "@/ui/table/columns";

export type Filled<V> = V | typeof PENDING | typeof FAILED;

interface Fill<Row, V> {
  /** Where the values are kept. Give it an area made from the index, so a new index clears them. */
  key: QueryKey;
  idOf: (row: Row) => string;
  /** False for rows that have the value already, or never have one. */
  needs: (row: Row) => boolean;
  /** How many rows go into one request. */
  batch: number;
  /** Values by id; a row left out counts as failed. Must use `api.fill`. */
  ask: (rows: Row[], signal: AbortSignal) => Promise<Record<string, V>>;
}

/**
 * Column values that take a while: worked out for the rows on screen, top first, and kept. It stops
 * when the tab is left or `key` changes, and scrolling picks up the rows that came into view.
 */
export function useFill<Row, V>({ key, idOf, needs, batch, ask }: Fill<Row, V>): { values: Readonly<Record<string, Filled<V>>>; onVisible: (rows: readonly Row[]) => void } {
  const client = useQueryClient();
  const { data: values = {} } = useQuery<Record<string, Filled<V>>>({ queryKey: key, queryFn: () => ({}), staleTime: Infinity, structuralSharing: false });
  const seen = useRef<readonly Row[]>([]);
  const work = useRef<AbortController | null>(null);

  // `_why`: what changed, so that each change asks again.
  const run = useEffectEvent(async (_why: string) => {
    if (work.current) return;
    const mine = new AbortController();
    work.current = mine;
    const put = (ids: readonly string[], value: (id: string) => Filled<V> | undefined) =>
      client.setQueryData<Record<string, Filled<V> | undefined>>(key, (all) => ({ ...all, ...Object.fromEntries(ids.map((id) => [id, value(id)])) }));
    while (!mine.signal.aborted) {
      const have = client.getQueryData<Record<string, Filled<V> | undefined>>(key) ?? {};
      const next = seen.current.filter((row) => needs(row) && have[idOf(row)] === undefined).slice(0, batch);
      if (!next.length) break;
      const ids = next.map(idOf);
      put(ids, () => PENDING);
      try {
        const found = await ask(next, mine.signal);
        put(ids, (id) => found[id] ?? FAILED);
      } catch (error) {
        put(ids, () => (isAbort(error) ? undefined : FAILED));
      }
    }
    if (work.current === mine) work.current = null;
  });

  const open = useTabOpen();
  const about = JSON.stringify(key);
  const [looks, setLooks] = useState(0);
  const isEmpty = Object.keys(values).length === 0; // a new index cleared them
  // What is still being asked for is dropped when the tab is left or the question changes.
  useEffect(() => () => {
    work.current?.abort();
    work.current = null;
    // oxlint-disable-next-line react/exhaustive-effect-dependencies
  }, [open, about]);
  useEffect(() => { if (open) void run(`${about} ${looks} ${isEmpty}`); }, [open, about, looks, isEmpty]);

  const onVisible = (rows: readonly Row[]) => {
    seen.current = rows;
    setLooks((n) => n + 1);
  };
  return { values, onVisible };
}
