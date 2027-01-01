import { Menu } from "@base-ui/react/menu";
import { ArrowClockwise, CalendarDots, Check, Clock, GearSix, type Icon, Moon, Sun, Timer, X } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { type ComponentProps, type ReactNode, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { indexStatusQuery, percentDone, startIndex } from "@/data/indexStatus";
import { useStartsByItself } from "@/data/firstIndex";
import { refreshRepo } from "@/data/refresh";
import { type Styles, useStyles } from "@/format/styles";
import { setTheme, switchSide, type Theme, themeOf, THEMES, useAppearance } from "@/look/appearance";
import { showIndexing } from "@/panels/indexing/Indexing";
import { customizeTheme } from "@/panels/theme/dock";
import { openSettings } from "@/panels/settings/openSettings";
import { savePrefs } from "@/state/prefs";
import { cn } from "@/ui/cn";
import { notifyFailure } from "@/ui/notice";
import { forgetTimes, useOwnTimes } from "@/ui/table/layouts";

const SQUARE = "tap grid size-8 shrink-0 place-items-center rounded border border-bd bg-surface hover:bg-hover disabled:opacity-50";
const ITEM = "flex w-full cursor-default items-center gap-2 px-3 py-1.5 outline-none data-highlighted:bg-hover touch:py-2.5";

export const IconButton = ({ icon: Icon, label, spin, ...rest }: ComponentProps<"button"> & { icon: Icon; label: string; spin?: boolean }) => (
  <button type="button" title={label} aria-label={label} className={SQUARE} {...rest}><Icon size={16} className={cn(spin && "animate-spin")} /></button>
);

/**
 * A button that also has choices. They open with a right-click, a long press, or a click on the corner
 * mark, which is there for people who would never try the other two.
 */
function WithChoices<T extends string>({ title, value, choices, onChoose, children, more }: {
  title: string; value: T; choices: readonly { id: T; label: ReactNode }[]; onChoose: (id: T) => void; children: ReactNode; /** Under the choices. */ more?: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  return (
    <span ref={box} className="relative" onContextMenu={(e) => { e.preventDefault(); setOpen(true); }}>
      {children}
      <button type="button" tabIndex={-1} aria-label={title} data-testid={`choices-${title.toLowerCase()}`} onClick={() => setOpen(true)}
        className="kl-corner absolute right-0 bottom-0 grid size-3 place-items-end p-0.5 opacity-45 hover:opacity-100 touch:size-5"><i className="border-4 border-t-0 border-r-0 border-transparent border-b-current" /></button>
      <Menu.Root open={open} onOpenChange={setOpen}>
        <Menu.Portal>
          <Menu.Positioner anchor={box} side="bottom" align="end" sideOffset={4} collisionPadding={8} className="z-50">
            <Menu.Popup className="kl-pop max-h-(--available-height) min-w-50 overflow-auto rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
              <p className="mb-0.5 border-b border-bd-soft px-3 pt-1 pb-1.5 text-(length:--fs-xs) text-muted">{title}</p>
              <Menu.RadioGroup value={value} onValueChange={(id: T) => onChoose(id)}>
                {choices.map(({ id, label }) => (
                  <Menu.RadioItem key={id} value={id} closeOnClick className={ITEM}>
                    <span className="flex flex-1 items-center gap-2">{label}</span><Menu.RadioItemIndicator><Check size={14} className="text-ok" /></Menu.RadioItemIndicator>
                  </Menu.RadioItem>
                ))}
              </Menu.RadioGroup>
              {more}
            </Menu.Popup>
          </Menu.Positioner>
        </Menu.Portal>
      </Menu.Root>
    </span>
  );
}

export function RefreshButton({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const refresh = useMutation({ mutationFn: () => refreshRepo(repo), onError: notifyFailure });
  return <IconButton icon={ArrowClockwise} label={t("header.refresh")} spin={refresh.isPending} disabled={refresh.isPending} onClick={() => refresh.mutate()} />;
}

const TIMES = ["auto", "relative", "absolute"] as const;
const TIME_ICON: Record<Styles["times"], Icon> = { auto: CalendarDots, relative: Timer, absolute: Clock };

/** The columns that keep their own way of writing times, each with the way back. */
function OwnTimes() {
  const { t } = useTranslation(["shell", "table"]);
  const own = useOwnTimes();
  // The two tables that kept the name of the page they once were.
  const slugOf = (table: string) => (table === "dashboard" || table === "dashboard-simple" ? "sources" : table === "bz-dashboard" ? "drives" : table.replace(/^bz-/, "").split("-")[0] ?? "");
  const tabOf = (table: string) => { const slug = slugOf(table); return t(`shell:tabs.${slug}` as "shell:tabs.tree", { defaultValue: "" }); };
  return (
    <>
      <Menu.Separator className="my-1 h-px bg-bd-soft" />
      <p className="px-3 pt-1 pb-1.5 text-(length:--fs-xs) text-muted">{t("shell:times.own")}</p>
      {!own.length && <p className="max-w-64 px-3 py-1.5 text-muted">{t("shell:times.none")}</p>}
      {own.map((o) => {
        const column = [tabOf(o.table), o.name].filter(Boolean).join(" › ");
        return <Menu.Item key={o.table + o.column} closeOnClick={false} title={t("shell:times.forget", { column })} className={ITEM} onClick={() => forgetTimes([o])}><span className="flex-1">{column}</span><span className="text-muted">{t(`table:timesAs.${o.as}`)}</span><X size={12} className="text-muted" /></Menu.Item>;
      })}
      <Menu.Separator className="my-1 h-px bg-bd-soft" />
      <Menu.Item disabled={!own.length} className={cn(ITEM, "data-disabled:opacity-50")} onClick={() => forgetTimes(own)}>{t("shell:times.all")}</Menu.Item>
    </>
  );
}

export function TimesButton() {
  const { t } = useTranslation("shell");
  const times = useStyles((s) => s.times);
  const choose = (next: Styles["times"]) => {
    useStyles.setState({ times: next });
    savePrefs({ time_format: next }).catch(notifyFailure);
  };
  return (
    <WithChoices title={t("times.title")} value={times} choices={TIMES.map((id) => ({ id, label: t(`times.${id}`) }))} onChoose={choose} more={<OwnTimes />}>
      <IconButton icon={TIME_ICON[times]} label={t("header.times", { now: t(`timesNow.${times}`) })} data-testid="time-button"
        onClick={() => choose(TIMES[(TIMES.indexOf(times) + 1) % TIMES.length] ?? "auto")} />
    </WithChoices>
  );
}

export function ThemeButton({ onOpen }: { onOpen?: () => void }) {
  const { t } = useTranslation(["shell", "themes"]);
  const theme = useAppearance((s) => s.theme);
  const own = useAppearance((s) => s.own);
  const dark = theme === "system" ? document.documentElement.classList.contains("dark") : themeOf(theme, own).dark;
  const choices = [
    ...THEMES.map(({ id, swatch }) => ({ id: id as Theme, swatch: swatch as string, name: t(`shell:themes.${id}`) })),
    ...own,
    { id: "system", swatch: "linear-gradient(90deg, #ffffff 50%, #101918 50%)", name: t("shell:themes.system") },
  ].map(({ id, swatch, name }) => ({
    id, label: <><span className="size-3.5 shrink-0 rounded-full border border-bd" style={{ background: swatch }} />{name}</>,
  }));
  return (
    <WithChoices title={t("shell:themes.title")} value={theme} choices={choices} onChoose={(id) => void setTheme(id).catch(notifyFailure)}
      more={<><Menu.Separator className="my-1 h-px bg-bd-soft" /><Menu.Item className={ITEM} data-testid="customize-theme" onClick={() => { onOpen?.(); customizeTheme(); }}>{t("themes:customize")}</Menu.Item><Menu.Item className={ITEM} onClick={() => openSettings("appearance")}>{t("shell:themes.more")}</Menu.Item></>}>
      <IconButton icon={dark ? Sun : Moon} label={t("shell:header.theme")} data-testid="theme-button" onClick={() => void switchSide().catch(notifyFailure)} />
    </WithChoices>
  );
}

export function SettingsButton({ onOpen }: { onOpen?: () => void }) {
  const { t } = useTranslation("shell");
  return <IconButton icon={GearSix} label={t("header.settings")} data-testid="settings-button" onClick={() => { onOpen?.(); openSettings(); }} />;
}

/** How much of the repository is indexed. */
export function IndexLine({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const { data } = useQuery(indexStatusQuery(repo));
  // A new repository has nothing to index yet, and its first index comes by itself.
  if (useStartsByItself(repo)) return null;
  // kopia can be slow to answer, for example while it cleans up. The window it opens says more.
  if (!data) return <button type="button" title={t("index.details")} data-testid="index-line" onClick={() => showIndexing(repo)} className="kl-late tap inline-flex h-8 shrink-0 items-center rounded border border-bd bg-surface2 px-2 text-xs whitespace-nowrap hover:bg-hover">{t("index.unknown")}</button>;
  const { building, never_indexed, via_server, indexed_snapshots: done = 0, snapshots } = data;
  const all = snapshots ?? "?";
  const pct = percentDone(data);
  const line = via_server ? t("age.browseOnly") : building ? [t("index.building", { done, all }), ...(pct === null ? [] : [`${pct}%`])].join(" · ")
    : never_indexed ? t("index.never") : t("index.line", { done, all });
  return (
    <button type="button" disabled={!!via_server} title={via_server ? t("index.viaServer") : t("index.details")} data-testid="index-line" onClick={() => showIndexing(repo)}
      className={cn("tap inline-flex h-8 shrink-0 items-center gap-1.5 rounded border px-2 text-xs whitespace-nowrap", building ? "border-warn-bd bg-warn-bg text-warn" : "border-bd bg-surface2 enabled:hover:bg-hover")}>
      {building && <span className="size-2 animate-pulse rounded-full bg-warn" />}{line}
    </button>
  );
}

/** Brings the index up to date. */
export function IndexButton({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const { data } = useQuery(indexStatusQuery(repo));
  const start = useMutation({ mutationFn: () => startIndex(repo), onError: notifyFailure });
  const isNew = useStartsByItself(repo);
  if (data?.via_server || isNew) return null;
  return (
    <button type="button" disabled={!!data?.building || start.isPending} onClick={() => start.mutate()} data-testid="index-button"
      title={data?.never_indexed ? t("index.firstTip") : t("index.updateTip")}
      className={cn("tap h-8 shrink-0 rounded bg-primary px-3 text-xs font-medium whitespace-nowrap text-primary-fg disabled:opacity-50", !data && "kl-late")}>
      {data?.never_indexed ? t("index.first") : t("index.update")}
    </button>
  );
}
