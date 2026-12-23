import { ContextMenu } from "@base-ui/react/context-menu";
import { ArrowClockwise, Check, Clock, ClockClockwise, type Icon, Moon, Sun, Timer } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import type { ComponentProps, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { indexStatusQuery, percentDone, refreshRepo, startIndex } from "@/data/indexStatus";
import { type Styles, useStyles } from "@/format/styles";
import { setTheme, switchSide, type Theme, THEMES, useAppearance } from "@/look/appearance";
import { savePrefs } from "@/state/prefs";
import { cn } from "@/ui/cn";
import { notifyFailure } from "@/ui/notice";

const SQUARE = "tap grid size-8 shrink-0 place-items-center rounded-md border border-bd bg-surface hover:bg-hover disabled:opacity-50";
const ITEM = "flex w-full cursor-default items-center gap-2 px-3 py-1.5 outline-none data-highlighted:bg-hover touch:py-2.5";

export const IconButton = ({ icon: Icon, label, spin, ...rest }: ComponentProps<"button"> & { icon: Icon; label: string; spin?: boolean }) => (
  <button type="button" title={label} aria-label={label} className={SQUARE} {...rest}><Icon size={16} className={cn(spin && "animate-spin")} /></button>
);

/** A button that also has choices: right-click, or a long press on a touch screen. */
function WithChoices<T extends string>({ value, choices, onChoose, children }: {
  value: T; choices: readonly { id: T; label: ReactNode }[]; onChoose: (id: T) => void; children: ReactNode;
}) {
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger className="relative after:absolute after:right-0.5 after:bottom-0.5 after:border-4 after:border-transparent after:border-r-faint after:border-b-faint after:content-['']">{children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="z-50">
          <ContextMenu.Popup className="kl-pop max-h-(--available-height) min-w-44 overflow-auto rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
            <ContextMenu.RadioGroup value={value} onValueChange={(id: T) => onChoose(id)}>
              {choices.map(({ id, label }) => (
                <ContextMenu.RadioItem key={id} value={id} closeOnClick className={ITEM}>
                  <span className="flex flex-1 items-center gap-2">{label}</span><ContextMenu.RadioItemIndicator><Check size={14} className="text-ok" /></ContextMenu.RadioItemIndicator>
                </ContextMenu.RadioItem>
              ))}
            </ContextMenu.RadioGroup>
          </ContextMenu.Popup>
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}

export function RefreshButton({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const refresh = useMutation({ mutationFn: () => refreshRepo(repo), onError: notifyFailure });
  return <IconButton icon={ArrowClockwise} label={t("header.refresh")} spin={refresh.isPending} disabled={refresh.isPending} onClick={() => refresh.mutate()} />;
}

const TIMES = ["auto", "relative", "absolute"] as const;
const TIME_ICON: Record<Styles["times"], Icon> = { auto: ClockClockwise, relative: Timer, absolute: Clock };

export function TimesButton() {
  const { t } = useTranslation("shell");
  const times = useStyles((s) => s.times);
  const choose = (next: Styles["times"]) => {
    useStyles.setState({ times: next });
    savePrefs({ time_format: next }).catch(notifyFailure);
  };
  return (
    <WithChoices value={times} choices={TIMES.map((id) => ({ id, label: t(`times.${id}`) }))} onChoose={choose}>
      <IconButton icon={TIME_ICON[times]} label={t("header.times", { now: t(`timesNow.${times}`) })} data-testid="time-button"
        onClick={() => choose(TIMES[(TIMES.indexOf(times) + 1) % TIMES.length] ?? "auto")} />
    </WithChoices>
  );
}

export function ThemeButton() {
  const { t } = useTranslation("shell");
  const theme = useAppearance((s) => s.theme);
  const dark = THEMES.some((x) => x.dark && x.id === theme) || (theme === "system" && document.documentElement.classList.contains("dark"));
  const choices = [
    ...THEMES.map(({ id, swatch }) => ({ id: id as Theme, swatch })),
    { id: "system" as Theme, swatch: "linear-gradient(90deg, #ffffff 50%, #101918 50%)" },
  ].map(({ id, swatch }) => ({
    id, label: <><span className="size-3.5 shrink-0 rounded-full border border-bd" style={{ background: swatch }} />{t(`themes.${id}`)}</>,
  }));
  return (
    <WithChoices value={theme} choices={choices} onChoose={(id) => void setTheme(id).catch(notifyFailure)}>
      <IconButton icon={dark ? Sun : Moon} label={t("header.theme")} data-testid="theme-button" onClick={() => void switchSide().catch(notifyFailure)} />
    </WithChoices>
  );
}

/** How much of the repository is indexed. */
export function IndexLine({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const { data } = useQuery(indexStatusQuery(repo));
  if (!data) return null;
  const { building, never_indexed, via_server, indexed_snapshots: done = 0, snapshots } = data;
  const all = snapshots ?? "?";
  const pct = percentDone(data);
  const line = via_server ? t("age.browseOnly") : building ? [t("index.building", { done, all }), ...(pct === null ? [] : [`${pct}%`])].join(" · ")
    : never_indexed ? t("index.never") : t("index.line", { done, all });
  return (
    <span title={via_server ? t("index.viaServer") : undefined} data-testid="index-line" className={cn("inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border px-2 text-xs whitespace-nowrap",
      building ? "border-warn-bd bg-warn-bg text-warn" : "border-bd bg-surface2")}>
      {building && <span className="size-2 animate-pulse rounded-full bg-warn" />}{line}
    </span>
  );
}

/** Brings the index up to date. */
export function IndexButton({ repo }: { repo: string }) {
  const { t } = useTranslation("shell");
  const { data } = useQuery(indexStatusQuery(repo));
  const start = useMutation({ mutationFn: () => startIndex(repo), onError: notifyFailure });
  if (!data || data.via_server) return null;
  return (
    <button type="button" disabled={!!data.building || start.isPending} onClick={() => start.mutate()} data-testid="index-button"
      title={data.never_indexed ? t("index.firstTip") : t("index.updateTip")}
      className="tap h-8 shrink-0 rounded-md bg-primary px-3 text-xs font-medium whitespace-nowrap text-primary-fg disabled:opacity-50">
      {data.never_indexed ? t("index.first") : t("index.update")}
    </button>
  );
}
