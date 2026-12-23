import { type CSSProperties, type ReactNode, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Place, Tab } from "@/address/places";
import { useRepoLabel } from "@/data/repoNames";
import { useDesign } from "@/look/design";
import { cn } from "@/ui/cn";
import { Contained } from "@/ui/Contained";
import { Loading } from "@/ui/Loading";
import { StillLoading } from "@/ui/stillLoading";
import { ViewError } from "@/ui/ViewError";
import { Screen } from "./Screen";
import { TabOpen } from "./tabOpen";

/**
 * How many tabs stay ready behind the open one. Building a large table again is what makes a return
 * slow on a weak computer; keeping every tab would make each window resize and update slow instead.
 */
const KEPT_READY = 2;

/** How long the tab before stays while a new one has nothing to show yet. After that it says "Loading…" itself. */
const PATIENCE = 300;

const nameOf = ({ repo, tab }: Place) => `${repo}/${tab}`;

/** Holds one tab's screen, and says when nothing on it is still loading. */
function Page({ name, onReady, children }: { name: string; onReady: (name: string) => void; children: ReactNode }) {
  const loading = useRef(0);
  const isThere = useRef(false);
  const look = () => { if (isThere.current && loading.current === 0) onReady(name); };
  const say = () => {
    loading.current += 1;
    return () => {
      loading.current -= 1;
      // What takes its place may have something to wait for as well.
      queueMicrotask(look);
    };
  };
  useLayoutEffect(() => {
    isThere.current = true;
    if (loading.current === 0) onReady(name);
    return () => { isThere.current = false; };
  }, [name, onReady]);
  return <StillLoading value={say}>{children}</StillLoading>;
}

/**
 * Shows the open tab and keeps the ones used just before it, with their scroll and selection. The page
 * before stays until the new one has something to show; on another repository it stays, dimmed, for as
 * long as that takes.
 */
export function TabHost({ open, tabs }: { open: Place; tabs: readonly Tab[] }) {
  const { t } = useTranslation("shell");
  const label = useRepoLabel();
  const change = useDesign<"fade" | "slide" | "none">("tabmotion", "fade");
  const [recent, setRecent] = useState<Place[]>([open]);
  const [ready, setReady] = useState<readonly string[]>([]);
  const [overdue, setOverdue] = useState("");
  /** The page on screen, and the one it is just taking the place of. */
  const [seen, setSeen] = useState(open);
  const [under, setUnder] = useState<Place | null>(null);
  const name = nameOf(open);
  const markReady = (page: string) => setReady((all) => (all.includes(page) ? all : [...all, page]));

  if (nameOf(recent[0] as Place) !== name) {
    const next = [open, ...recent.filter((p) => nameOf(p) !== name)].slice(0, KEPT_READY + 1);
    if (!next.some((p) => nameOf(p) === nameOf(seen))) next.push(seen);
    setRecent(next);
    setReady(ready.filter((r) => next.some((p) => nameOf(p) === r)));
    setOverdue("");
  }
  const isWaiting = nameOf(seen) !== name;
  if (isWaiting && (ready.includes(name) || overdue === name)) {
    setUnder(change === "none" ? null : seen);
    setSeen(open);
  }
  const changesRepo = isWaiting && seen.repo !== open.repo;
  useEffect(() => {
    if (!isWaiting || changesRepo) return;
    const timer = setTimeout(() => setOverdue(name), PATIENCE);
    return () => clearTimeout(timer);
  }, [isWaiting, changesRepo, name]);

  // In a fixed order: moving an element in the page would reset its scroll.
  const inOrder = recent.toSorted((a, b) => nameOf(a).localeCompare(nameOf(b)));
  const slides = change === "slide" && under?.repo === seen.repo;
  const order = tabs.map((x) => x.id);
  const way = under && order.indexOf(seen.tab) < order.indexOf(under.tab) ? -1 : 1;
  return (
    <div className="relative h-full">
      {inOrder.map((place) => {
        const at = nameOf(place);
        const isOpen = at === name;
        const isSeen = at === nameOf(seen);
        const isUnder = !!under && at === nameOf(under);
        const isComing = isSeen && !!under;
        return (
          <div
            key={at}
            aria-hidden={!isOpen}
            inert={!isOpen}
            style={isComing ? { "--kl-way": way } as CSSProperties : undefined}
            onAnimationEnd={(e) => { if (isComing && e.target === e.currentTarget) setUnder(null); }}
            className={cn("absolute inset-0 bg-canvas", isComing && ["z-1", slides ? "kl-page-slide" : "kl-page-in"], isSeen && changesRepo && "kl-waiting",
              // The browser keeps what it drew of a tab kept ready but does no work for it until it shows again.
              !isSeen && !isUnder && (isOpen ? "invisible" : "invisible [content-visibility:hidden]"))}
          >
            <TabOpen value={isOpen}><Page name={at} onReady={markReady}>
              <Contained renderFault={(error, retry) => <ViewError title={t("tabFault")} error={error} onRetry={retry} />}><Suspense fallback={<Loading />}><Screen place={place} /></Suspense></Contained>
            </Page></TabOpen>
          </div>
        );
      })}
      {changesRepo && (
        <output className="kl-late absolute inset-x-0 top-16 z-10 mx-auto w-fit rounded-md border border-bd bg-surface px-4 py-2 text-sm shadow-lg">{t("loadingRepo", { name: label(open.repo) })}</output>
      )}
    </div>
  );
}
