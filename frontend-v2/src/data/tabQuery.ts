import { useQuery, type UseQueryOptions, type UseQueryResult } from "@tanstack/react-query";
import { inBackground } from "@/api/client";
import { type TabUse, useTabUse } from "@/shell/tabOpen";
import { isHeld } from "./held";

const AWAY = 5 * 60_000;
/** Back at a window that was hidden for a while: what it shows is asked for again. A quick look elsewhere costs nothing. */
const whenBack: UseQueryOptions["refetchOnWindowFocus"] = ({ state }) => !isHeld() && Date.now() - state.dataUpdatedAt > AWAY;

function fitted(options: UseQueryOptions, tab: TabUse): UseQueryOptions {
  if (tab === "open") return { refetchOnWindowFocus: whenBack, ...options };
  if (tab === "kept") return { ...options, enabled: false };
  const { queryFn } = options;
  return typeof queryFn === "function" ? { ...options, queryFn: (context) => inBackground(() => queryFn(context)) } : options;
}

/** Makes a query's options fit what the tab is there for, for `useQueries`. */
export function useFitted(): <Options extends object>(options: Options) => Options {
  const tab = useTabUse();
  return (options) => fitted(options as UseQueryOptions, tab) as typeof options;
}

function useInTab(options: UseQueryOptions): UseQueryResult {
  return useQuery(fitted(options, useTabUse()));
}

/**
 * `useQuery` for what a tab shows. Behind another tab it asks for nothing; opened again, it shows what
 * it had at once and asks anew when that has become old. In a tab that loads before it is opened, it
 * asks behind everything a click asks for. Outside the tabs it is plain `useQuery`.
 */
export const useTabQuery = useInTab as typeof useQuery;
