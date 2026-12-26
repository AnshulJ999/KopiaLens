import { create } from "zustand";
import { appUrl, desktopApp } from "@/boot";
import { recall, remember } from "@/state/browser";
import { i18next } from "@/text/i18n";
import { notify, notifyInfo, notifyWarning } from "@/ui/notice";

/*
 * What the desktop app's own window needs and a browser already has: zoom, a word about finished
 * downloads, and a way out into a browser. Each window keeps its own zoom.
 */
const LEVELS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];
const SAME = 1e-6;
/** One pinch on a touchpad sends dozens of wheel events. */
const PINCH = 150;

const view = desktopApp?.webview?.getCurrentWebview();
const KEPT = `kl-zoom-${view?.label ?? ""}` as const;

export const useZoom = create<{ level: number }>()(() => ({ level: 1 }));

function setZoom(level: number, tell = true): void {
  if (!view || level === useZoom.getState().level) return;
  useZoom.setState({ level });
  void view.setZoom(level).catch(() => { /* the window stays as it is */ });
  remember(KEPT, String(level));
  if (tell) notify(i18next.t("help:zoom.now", { percent: Math.round(level * 100) }));
}

/** The next level up or down. A level that isn't one of the steps goes to the nearest one that way. */
export function stepZoom(up: boolean): void {
  const { level } = useZoom.getState();
  setZoom((up ? LEVELS.find((l) => l > level + SAME) : LEVELS.findLast((l) => l < level - SAME)) ?? level);
}
export const resetZoom = (): void => setZoom(1);

export const openInBrowser = (): void => void window.open(location.origin + appUrl("/?open-in-browser=1"), "_blank");

/** Another window at the same place. The app takes the word out of the address again. */
function openAnother(): void {
  const at = new URL(location.href);
  at.searchParams.set("new-window", "1");
  window.open(at, "_blank");
}

function sayDownloaded(event: Event): void {
  const { ok, name = "", folder = "" } = (event as CustomEvent<{ ok?: boolean; name?: string; folder?: string } | null>).detail ?? {};
  if (!ok) return notifyWarning(i18next.t("help:download.failed", { name: name || i18next.t("help:download.it") }));
  notifyInfo(i18next.t("help:download.saved", { name, folder }), { label: i18next.t("help:download.show"), run: () => location.assign(appUrl("/?kl-reveal-download=1")) });
}

/** Called once, before the page is drawn. Does nothing in a browser. */
export function startDesktop(): void {
  window.addEventListener("kl-downloaded", sayDownloaded);
  if (!view) return;
  setZoom(Number(recall(KEPT, "1")) || 1, false);
  document.addEventListener("keydown", (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    if (e.key === "=" || e.key === "+") stepZoom(true);
    else if (e.key === "-" || e.key === "_") stepZoom(false);
    else if (e.key === "0") resetZoom();
    else if (e.key.toLowerCase() === "n" && !e.shiftKey) { if (!e.repeat) openAnother(); }
    else return;
    e.preventDefault();
  });
  let last = 0;
  document.addEventListener("wheel", (e) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    if (e.timeStamp - last < PINCH) return;
    last = e.timeStamp;
    stepZoom(e.deltaY < 0);
  }, { passive: false });
}
