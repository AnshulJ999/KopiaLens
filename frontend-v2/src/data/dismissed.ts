import { useQuery } from "@tanstack/react-query";
import { layoutsQuery, useKeptLayout } from "@/ui/table/layouts";
import { LATE_MAINTENANCE, type RepositoryStats } from "./stats";

/** What was dismissed and when, by a name that is new once the same thing happens again. */
interface Dismissed {
  version: 1;
  at: Readonly<Record<string, number>>;
}
const KEPT = 200;
const NONE: Dismissed["at"] = {};

/** What the user has put aside, on every device. */
export function useDismissed() {
  const [kept, keep] = useKeptLayout<Dismissed>("alerts");
  const { isLoading } = useQuery(layoutsQuery);
  const at = kept?.at ?? NONE;
  return {
    /** What was dismissed isn't known yet. */
    isLoading,
    names: Object.keys(at),
    isDismissed: (name: string): boolean => name in at,
    dismiss: (names: readonly string[]): void => {
      const gone = Object.fromEntries(names.map((name) => [name, Date.now()]));
      keep((saved) => ({ version: 1, at: Object.fromEntries(Object.entries({ ...saved?.at, ...gone }).toSorted(([, a], [, b]) => b - a).slice(0, KEPT)) }));
    },
    bringBack: (names: readonly string[]): void =>
      keep((saved) => ({ version: 1, at: Object.fromEntries(Object.entries(saved?.at ?? {}).filter(([name]) => !names.includes(name))) })),
  };
}

/** Maintenance that is overdue. After the next full run, another gap is news. */
export const maintenanceName = (repo: string, lastFull: string | null): string => `maintenance|${repo}|${lastFull ?? ""}`;

type Check = RepositoryStats["health"][number];
const CHECK = "check";
/** A check of a repository's health. The figures in its title change all the time, so they aren't part of its name. */
export const checkName = (repo: string, { id, title }: Check, lastFull: string | null): string =>
  (LATE_MAINTENANCE.has(id) ? maintenanceName(repo, lastFull) : `${CHECK}|${repo}|${id}|${title.replace(/\d+([.,]\d+)*/g, "#")}`);
/** Those of them that are about one repository. */
export const checksOf = (repo: string, names: readonly string[]): string[] => names.filter((name) => name.startsWith(`${CHECK}|${repo}|`));
