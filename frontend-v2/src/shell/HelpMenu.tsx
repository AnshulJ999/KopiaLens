import { Menu } from "@base-ui/react/menu";
import { Minus, Plus, Question } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appUrl, boot, inDesktopApp } from "@/boot";
import { accountQuery } from "@/data/account";
import { queryClient } from "@/data/client";
import { helpQuery, versionName } from "@/data/help";
import { showDiagnostics } from "@/panels/help/Diagnostics";
import { showFeedback } from "@/panels/help/Feedback";
import { showDocs } from "@/panels/help/openDocs";
import { showReport } from "@/panels/help/Report";
import { startTour } from "@/panels/help/tour";
import { showUpdate, useUpdateCheck } from "@/panels/help/Update";
import { Button, IconButton } from "@/ui/Button";
import { MENU_POPUP, MenuEntries, type MenuEntry } from "@/ui/menu/entries";
import { openInBrowser, resetZoom, stepZoom, useZoom } from "./desktop";
import { IconButton as HeaderButton } from "./HeaderButtons";

const ON_ITS_WAY = 300;

async function signOut(): Promise<void> {
  await api.post("/api/auth/logout").catch(() => { /* the sign-in page says what is wrong */ });
  location.assign(appUrl("/login"));
}

function ZoomRow() {
  const { t } = useTranslation("help");
  const { level } = useZoom();
  return (
    <div className="flex items-center gap-1 px-3 py-1">
      <span className="flex-1">{t("zoom.title")}</span>
      <IconButton look="normal" icon={Minus} size={12} label={t("zoom.out")} className="size-6" onClick={() => stepZoom(false)} />
      <span className="w-11 text-center tabular-nums">{Math.round(level * 100)}%</span>
      <IconButton look="normal" icon={Plus} size={12} label={t("zoom.in")} className="size-6" onClick={() => stepZoom(true)} />
      <Button look="quiet" className="h-6" disabled={level === 1} title={t("zoom.resetTip")} onClick={resetZoom}>{t("zoom.reset")}</Button>
    </div>
  );
}

/** The same entries, with something that happens first whichever is chosen. */
const after = (first: (() => void) | undefined, entries: MenuEntry[]): MenuEntry[] =>
  (first ? entries.map((e) => (typeof e === "object" && "run" in e ? { ...e, run: () => { first(); e.run(); } } : e)) : entries);

/** Everything about KopiaLens itself: how it works, who to ask, its version, and who is signed in. `onPick`: what it stands in closes. */
export function HelpMenu({ onAbout, onPick }: { onAbout?: () => void; onPick?: () => void }) {
  const { t } = useTranslation("help");
  const [open, setOpen] = useState(false);
  const { data: help } = useQuery(helpQuery);
  const { data: account } = useQuery(accountQuery);
  const { check, isChecking } = useUpdateCheck();
  const signedIn = account?.sign_in_on ? account.username : null;
  const discord = help?.links.discord;
  const entries: MenuEntry[] = [
    { id: "docs", label: t("menu.docs"), run: () => showDocs() },
    // The menu has to be gone before the tour can point at what is under it.
    { id: "tour", label: t("menu.tour"), testId: "help-tour", run: () => { setTimeout(startTour, ON_ITS_WAY); } },
    ...(discord ? [{ id: "discord", label: t("menu.discord"), run: () => { window.open(discord, "_blank", "noopener"); } }] : []),
    "line",
    { id: "report", label: t("menu.report"), testId: "help-report", run: showReport },
    { id: "diagnostics", label: t("menu.diagnostics"), run: showDiagnostics },
    { id: "feedback", label: t("menu.feedback"), testId: "help-feedback", run: showFeedback },
    "line",
    { id: "updates", label: t(isChecking ? "menu.checking" : "menu.updates"), off: isChecking ? t("menu.checking") : null, run: check },
    ...(onAbout ? [{ id: "about", label: t("menu.about"), run: onAbout }] : []),
  ];
  const last: MenuEntry[] = [
    ...(inDesktopApp && help?.access !== "window" ? [{ id: "browser", label: t("menu.browser"), run: openInBrowser }] : []),
    ...(signedIn ? ["line" as const, { heading: t("menu.signedIn", { name: signedIn }) }, ...(boot.homeAssistant ? [] : [{ id: "sign-out", label: t("menu.signOut"), testId: "sign-out", run: () => void signOut() }])] : []),
  ];
  const label = t(signedIn ? "menu.titleAccount" : "menu.title");
  const show = (next: boolean) => {
    setOpen(next);
    if (next) void queryClient.invalidateQueries({ queryKey: helpQuery.queryKey });
  };
  return (
    <Menu.Root open={open} onOpenChange={show}>
      <Menu.Trigger render={<HeaderButton icon={Question} label={label} data-testid="help-button" />} />
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="end" sideOffset={4} collisionPadding={8} className="z-50">
          <Menu.Popup className={MENU_POPUP} data-testid="help-menu">
            <MenuEntries entries={after(onPick, entries)} />
            {inDesktopApp && <><Menu.Separator className="my-1 h-px bg-bd-soft" /><ZoomRow /></>}
            {last[0] === "line" && <Menu.Separator className="my-1 h-px bg-bd-soft" />}
            <MenuEntries entries={after(onPick, last)} />
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** Shown while a newer version is out. */
export function UpdateButton() {
  const { t } = useTranslation("help");
  const { data } = useQuery({ ...helpQuery, select: (h) => h.update });
  if (!data?.available) return null;
  return (
    <button type="button" data-testid="update-button" onClick={showUpdate} title={t("update.tip", { version: versionName({ version: data.latest ?? "", beta: data.latest_beta }) })}
      className="tap h-8 shrink-0 rounded border border-ok-bd bg-ok-bg px-2 text-xs whitespace-nowrap text-ok">{t("update.available")}</button>
  );
}
