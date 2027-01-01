import { type CSSProperties, type ReactNode, startTransition, Suspense, useDeferredValue, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMaintenanceNow } from "@/actions/maintenanceNow";
import type { Place, Tab } from "@/address/places";
import { useRepoLabel } from "@/data/repoNames";
import { useDesign } from "@/look/design";
import { usePref } from "@/state/prefs";
import { cn } from "@/ui/cn";
import { Contained } from "@/ui/Contained";
import { Loading } from "@/ui/Loading";
import { LoadingReason, StillLoading } from "@/ui/stillLoading";
import { ViewError } from "@/ui/ViewError";
import { nameOf, useAhead } from "./ahead";
import { Screen } from "./Screen";
import { TabUsed } from "./tabOpen";

/**
 * How many tabs stay ready behind the open one. Building a large table again is what makes a return
 * slow on a weak computer; keeping every tab would make each window resize and update slow instead.
 */
const KEPT_READY = 2;

/** How long the tab before stays while a new one still loads. Most have their rows within a moment, and then are never seen empty. */
const PATIENCE = { once: 80, wait: 300 };

/** Holds one tab's screen, and says when nothing on it is still loading. */
function Page({ name, repo, onReady, children }: { name: string; repo: string; onReady: (name: string, isReady: boolean) => void; children: ReactNode }) {
  const { t } = useTranslation("maintenance");
  const maintenance = useMaintenanceNow(repo);
  const loading = useRef(0);
  const isThere = useRef(false);
  const look = () => { if (isThere.current && loading.current === 0) onReady(name, true); };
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
    if (loading.current === 0) onReady(name, true);
    return () => {
      isThere.current = false;
      onReady(name, false);
    };
  }, [name, onReady]);
  return <StillLoading value={say}><LoadingReason value={maintenance && t("now.slow", { now: maintenance })}>{children}</LoadingReason></StillLoading>;
}

/**
 * Shows the open tab, keeps the ones used just before it with their scroll and selection, and builds
 * the ones that are likely to come next (ahead.ts). A page that still loads takes over after a moment;
 * on another repository the page before stays, dimmed, for as long as that takes.
 */
export function TabHost({ open: asked, tabs }: { open: Place; tabs: readonly Tab[] }) {
  // The tab that was clicked lights up first; its page takes longer to build, and another click may come before it is.
  const repo = useDeferredValue(asked.repo);
  const tab = useDeferredValue(asked.tab);
  const open: Place = { repo, tab };
  const { t } = useTranslation("shell");
  const label = useRepoLabel();
  const change = usePref("tab_motion");
  const meanwhile = useDesign<"once" | "dim" | "wait">("tabwait", "once");
  const [recent, setRecent] = useState<Place[]>([open]);
  const [ready, setReady] = useState<readonly string[]>([]);
  const [overdue, setOverdue] = useState("");
  /** The page on screen, and the one it is just taking the place of. */
  const [seen, setSeen] = useState(open);
  const [under, setUnder] = useState<Place | null>(null);
  const name = nameOf(open);
  /** The page that asks for things. One kept ready is shown as it was first, and wakes up after that. */
  const [awake, setAwake] = useState(name);
  /** The open page when it had to be built, so it has to ask at once. */
  const [built, setBuilt] = useState(name);
  const markReady = (page: string, isReady: boolean) =>
    setReady((all) => (all.includes(page) === isReady ? all : isReady ? [...all, page] : all.filter((x) => x !== page)));
  const ahead = useAhead(open, recent, ready);

  if (nameOf(recent[0] as Place) !== name) {
    const next = [open, ...recent.filter((p) => nameOf(p) !== name)].slice(0, KEPT_READY + 1);
    if (!next.some((p) => nameOf(p) === nameOf(seen))) next.push(seen);
    setRecent(next);
    setOverdue("");
    setBuilt(recent.some((p) => nameOf(p) === name) ? "" : name);
  }
  useEffect(() => {
    // After the next frame is drawn, and in pieces that a click can interrupt.
    const frame = requestAnimationFrame(() => startTransition(() => setAwake(name)));
    return () => cancelAnimationFrame(frame);
  }, [name]);
  const isWaiting = nameOf(seen) !== name;
  if (isWaiting && (ready.includes(name) || overdue === name)) {
    setUnder(change === "none" ? null : seen);
    setSeen(open);
  }
  const changesRepo = isWaiting && seen.repo !== open.repo;
  const isDimmed = changesRepo || (isWaiting && meanwhile === "dim");
  const patience = isDimmed ? null : PATIENCE[meanwhile === "wait" ? "wait" : "once"];
  useEffect(() => {
    if (!isWaiting || patience === null) return;
    const timer = setTimeout(() => setOverdue(name), patience);
    return () => clearTimeout(timer);
  }, [isWaiting, patience, name]);

  // In a fixed order: moving an element in the page would reset its scroll.
  const inOrder = [...recent, ...ahead].toSorted((a, b) => nameOf(a).localeCompare(nameOf(b)));
  const slides = change === "slide" && under?.repo === seen.repo;
  const order = tabs.map((x) => x.slug);
  const way = under && order.indexOf(seen.tab) < order.indexOf(under.tab) ? -1 : 1;
  return (
    <div className="relative h-full">
      {inOrder.map((place) => {
        const at = nameOf(place);
        const isOpen = at === name;
        const isSeen = at === nameOf(seen);
        const isUnder = !!under && at === nameOf(under);
        const isComing = isSeen && !!under;
        const isAhead = ahead.includes(place);
        return (
          <div
            key={at}
            aria-hidden={!isOpen}
            inert={!isOpen}
            style={isComing ? { "--kl-way": way } as CSSProperties : undefined}
            onAnimationEnd={(e) => { if (isComing && e.target === e.currentTarget) setUnder(null); }}
            className={cn("absolute inset-0 bg-canvas", isComing && ["z-1", slides ? "kl-page-slide" : "kl-page-in"], isSeen && isDimmed && "kl-waiting",
              // The browser keeps what it drew of a tab kept ready but does no work for it until it shows again.
              !isSeen && !isUnder && (isOpen || isAhead ? "invisible" : "invisible [content-visibility:hidden]"))}
          >
            <TabUsed value={at === awake || (isOpen && at === built) ? "open" : isAhead ? "ahead" : "kept"}><Page name={at} repo={place.repo} onReady={markReady}>
              <Contained renderFault={(error, retry) => <ViewError title={t("tabFault")} error={error} onRetry={retry} />}><Suspense fallback={<Loading />}><Screen place={place} /></Suspense></Contained>
            </Page></TabUsed>
          </div>
        );
      })}
      {isDimmed && (
        <output className="kl-late absolute inset-x-0 top-16 z-10 mx-auto w-fit rounded-md border border-bd bg-surface px-4 py-2 text-sm shadow-lg">
          {t("loadingRepo", { name: changesRepo ? label(open.repo) : t(`tabs.${open.tab}` as "tabs.tree") })}
        </output>
      )}
    </div>
  );
}
