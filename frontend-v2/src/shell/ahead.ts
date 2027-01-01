import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { Place } from "@/address/places";
import { usePointed } from "@/address/pointed";
import { appQuery, repoKind } from "@/data/app";
import { queryClient } from "@/data/client";
import { diskLookupQuery } from "@/data/diskLookup";
import { useIsPhone } from "@/look/layout";
import { whenIdle } from "@/ui/later";

/**
 * Tabs that are built out of sight before they are opened, because their first answer can take most of
 * a second. The others are left out: they are quick, and opening Repository or Policies can start kopia.
 */
const SLOW = ["snapshots", "excluded", "tree", "search"];
/** Of those, the ones that cost the server little, loaded once the open page stands. */
const LIGHT = ["snapshots", "excluded"];

/** How long nothing else has to happen before one is loaded unasked. */
const CALM = 600;
/** One that takes longer than this is left alone. */
const LONGEST = 15_000;

export const nameOf = ({ repo, tab }: Place): string => `${repo}/${tab}`;
const isSame = (a: Place | null, b: Place) => !!a && nameOf(a) === nameOf(b);

/** An error counts as well: the tab itself says it once it is opened, and asks again. */
const hasAnswer = ({ repo, tab }: Place): boolean => queryClient.getQueryCache()
  .findAll({ queryKey: tab === "snapshots" ? [tab, repo, "list"] : [tab, repo] }).some(({ state }) => state.data !== undefined || state.error !== null);

/** Whether loading it now helps. Without Everything, looking at Excluded can start a count of the disks. */
async function isWorthIt(place: Place): Promise<boolean> {
  if (hasAnswer(place)) return false;
  return place.tab !== "excluded" || (await queryClient.fetchQuery(diskLookupQuery).catch(() => null))?.provider === "everything";
}

async function firstOf(repo: string, tabs: readonly string[]): Promise<Place | null> {
  for (const tab of tabs) if (await isWorthIt({ repo, tab })) return { repo, tab };
  return null;
}

/** A connection that is slow or paid for by the megabyte loads only what is opened. */
function isCostly(): boolean {
  const { connection } = navigator as { connection?: { saveData?: boolean; effectiveType?: string } };
  return !!connection && (!!connection.saveData || (connection.effectiveType ?? "4g") !== "4g");
}

/**
 * The tabs to build besides the ones that were opened: the one the pointer is on, and, one at a time,
 * the ones in LIGHT. `built`: the opened ones; `ready`: the names of all that have their content.
 */
export function useAhead(open: Place, built: readonly Place[], ready: readonly string[]): readonly Place[] {
  const phone = useIsPhone();
  const { data: isKopia = false } = useQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.id === open.repo && repoKind(r) === "kopia") });
  const pointed = usePointed((s) => s.place);
  const [aimed, setAimed] = useState<Place | null>(null);
  const [quiet, setQuiet] = useState<Place | null>(null);
  const [givenUp, setGivenUp] = useState<readonly string[]>([]);
  const { repo } = open;
  const isDone = (place: Place) => place.repo !== repo || ready.includes(nameOf(place)) || built.some((b) => isSame(b, place));
  if (quiet && isDone(quiet)) setQuiet(null);
  if (aimed && (!isSame(pointed, aimed) || isDone(aimed))) setAimed(null);

  useEffect(() => {
    if (!isKopia || !pointed || pointed.repo !== repo || !SLOW.includes(pointed.tab)) return;
    let gone = false;
    void isWorthIt(pointed).then((worth) => { if (worth && !gone) setAimed(pointed); });
    return () => { gone = true; };
  }, [isKopia, pointed, repo]);

  /** The open page once it has its content; every move to another one starts the wait again. */
  const standing = ready.includes(nameOf(open)) && nameOf(open);
  useEffect(() => {
    if (phone || !isKopia || !standing || quiet || isCostly()) return;
    let gone = false;
    const left = LIGHT.filter((tab) => !givenUp.includes(nameOf({ repo, tab })));
    const timer = setTimeout(() => whenIdle(() => void firstOf(repo, left).then((next) => { if (next && !gone) setQuiet(next); })), CALM);
    return () => { gone = true; clearTimeout(timer); };
  }, [phone, isKopia, standing, quiet, givenUp, repo]);
  useEffect(() => {
    if (!quiet) return;
    const timer = setTimeout(() => {
      setGivenUp((all) => [...all, nameOf(quiet)]);
      setQuiet(null);
    }, LONGEST);
    return () => clearTimeout(timer);
  }, [quiet]);

  return [quiet, aimed].filter((p, i, all): p is Place => !!p && !isDone(p) && !(i && isSame(all[0] ?? null, p)));
}
