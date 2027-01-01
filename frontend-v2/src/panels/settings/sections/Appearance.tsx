import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { pictureOf, plainFont, setFont, setSizes, type Theme, THEMES, useAppearance } from "@/look/appearance";
import { customizeTheme } from "@/panels/theme/dock";
import { ThemePicture } from "@/panels/theme/ThemePicture";
import { Mark } from "@/shell/Logo";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { resetLayouts, useArranged } from "@/ui/table/layouts";
import { savePrefs, usePref } from "@/state/prefs";
import { Pick, SavedInput, SetButton } from "../controls";
import { reloadConfigCopies } from "../data";
import { fieldOf, type Key } from "../fields";
import { useNames } from "../names";
import { Row, Setting } from "../Row";
import { saveSetting, useValue } from "../values";

const Several = ({ children, ...rest }: React.ComponentProps<"div">) => <div {...rest} className="flex flex-wrap gap-1.5 touch:gap-2">{children}</div>;

function Themes() {
  const { t } = useTranslation("shell");
  const { t: s } = useTranslation("settings");
  const { t: own } = useTranslation("themes");
  const state = useAppearance();
  const { theme, own: mine, lightTheme, darkTheme } = state;
  const all: { id: Theme; shows: readonly string[]; name: string; tip: string }[] = [
    ...THEMES.map((x) => ({ id: x.id, shows: [x.id], name: t(`themes.${x.id}`), tip: s(x.dark ? "darkTheme" : "lightTheme") })),
    ...mine.map((x) => ({ id: x.id, shows: [x.id], name: x.name, tip: own("own") })),
    { id: "system", shows: [lightTheme, darkTheme], name: t("themes.system"), tip: s("systemTheme") },
  ];
  return (
    <div className="space-y-2">
      <div className="grid grid-cols-[repeat(auto-fill,minmax(7.25rem,1fr))] gap-2">
        {all.map(({ id, shows, name, tip }) => (
          <Pick key={id} on={theme === id} title={tip} data-testid={`theme-${id}`} className="h-auto flex-col items-stretch gap-1 p-1.5 touch:h-auto" onClick={() => void saveSetting("theme", id)}>
            <ThemePicture of={shows.map((one) => pictureOf(one, state))} />
            <span className="truncate px-0.5 text-left">{name}</span>
          </Pick>
        ))}
      </div>
      <SetButton data-testid="customize-theme" onClick={customizeTheme}>{own("customize")}</SetButton>
    </div>
  );
}

/** One of the two sizes of a custom density. The page follows while it is moved; it is saved when let go. */
function Size({ name, now, onMove }: { name: "density_pct" | "density_space"; now: number; onMove: (value: number) => void }) {
  const { t } = useTranslation("settings");
  const field = fieldOf(name);
  const [min, max] = field.kind === "number" ? [field.min, field.max] : [0, 100];
  return (
    <label className="flex items-center gap-3 text-xs">
      <span className="w-16 shrink-0">{t(`sizes.${name}`)}</span>
      <span className="text-muted tabular-nums">{min}%</span>
      <input type="range" min={min} max={max} step={1} value={now} data-testid={`set-${name}`} className="min-w-0 flex-1 accent-(--fg)"
        onChange={(e) => onMove(Number(e.target.value))} onPointerUp={() => void saveSetting(name, now)} onKeyUp={() => void saveSetting(name, now)} />
      <span className="text-muted tabular-nums">{max}%</span><b className="w-10 text-right font-medium tabular-nums">{now}%</b>
    </label>
  );
}

function Density() {
  const { t } = useTranslation("settings");
  const { density, densityPct, densitySpace } = useAppearance();
  const { choiceOf } = useNames();
  const field = fieldOf("density");
  return (
    <div className="space-y-2">
      <Several>{field.kind === "pick" && field.of.map((id) => <Pick key={id} on={density === id} data-testid={`density-${id}`} onClick={() => void saveSetting("density", id)}>{choiceOf("density", id)}</Pick>)}</Several>
      {density === "custom" && (
        <fieldset className="space-y-1.5" aria-label={t("choices.density.custom")}>
          <Size name="density_pct" now={densityPct} onMove={(v) => setSizes({ densityPct: v })} />
          <Size name="density_space" now={densitySpace} onMove={(v) => setSizes({ densitySpace: v })} />
        </fieldset>
      )}
    </div>
  );
}

const FONTS = { inter: ["Inter", "Inter"], geist: ["Geist", "Geist"], plex: ["IBM Plex Sans", "IBM Plex Sans"], system: [null, "ui-sans-serif, system-ui"] } as const;
const USUAL_FONTS = ["Segoe UI", "Segoe UI Variable", "Calibri", "Verdana", "Tahoma", "Arial", "Helvetica Neue", "SF Pro Text", "Roboto", "Ubuntu", "Noto Sans", "Cascadia Code", "Consolas", "Atkinson Hyperlegible"];
/** Whether this computer has a font: text in it is as wide as in the fallback only when it doesn't. */
function isInstalled(name: string): boolean {
  const draw = document.createElement("canvas").getContext("2d");
  if (!draw) return true;
  const widthIn = (font: string) => { draw.font = `40px ${font}`; return draw.measureText("mmmmmwwwwwiiiii1234567890").width; };
  return ["monospace", "serif"].some((other) => widthIn(`"${plainFont(name)}", ${other}`) !== widthIn(other));
}
function Fonts() {
  const { t } = useTranslation("settings");
  const { font, fontName } = useAppearance();
  const choose = (name: string) => void setFont(plainFont(name) ? "own" : "inter", plainFont(name)).catch(notifyFailure);
  return (
    <Several>
      {(Object.keys(FONTS) as (keyof typeof FONTS)[]).map((id) => (
        <Pick key={id} on={font === id} title={id === "system" ? t("systemFont") : undefined} style={{ fontFamily: `${FONTS[id][1]}, sans-serif` }} onClick={() => void saveSetting("font", id)}>{FONTS[id][0] ?? t("system")}</Pick>
      ))}
      <span className="flex items-center gap-1.5">
        <SavedInput value={fontName} list="kl-fonts" data-testid="set-font-name" aria-label={t("ownFont")} placeholder={t("ownFont")} title={t("ownFontTip")} onSave={choose} className={cn("w-48", font === "own" && "border-fg")} style={fontName ? { fontFamily: `"${plainFont(fontName)}", sans-serif` } : undefined} />
        <datalist id="kl-fonts">{USUAL_FONTS.map((name) => <option key={name} value={name}>{name}</option>)}</datalist>
        {font === "own" && !isInstalled(fontName) && <span className="text-xs text-warn">{t("fontMissing")}</span>}
      </span>
    </Several>
  );
}

const SAMPLES = [["Documents", true], ["photo.jpg", false], ["song.mp3", false], ["report.pdf", false], ["budget.xlsx", false], ["backup.zip", false]] as const;
function FileIcons() {
  const { value } = useValue("file_icons");
  const { choiceOf } = useNames();
  const field = fieldOf("file_icons");
  return (
    <Several>
      {field.kind === "pick" && field.of.map((id) => (
        <Pick key={id} on={value === id} data-testid={`icons-${id}`} className="h-auto flex-col items-start gap-1 px-3 py-1.5 touch:h-auto" onClick={() => void saveSetting("file_icons", id)}>
          {choiceOf("file_icons", id)}
          <span className="flex items-center gap-1 text-sm">{SAMPLES.map(([name, folder]) => <ItemIcon key={name} path={name} folder={folder} set={String(id)} />)}</span>
        </Pick>
      ))}
    </Several>
  );
}

function Logos() {
  const { value } = useValue("logo");
  const { choiceOf } = useNames();
  const field = fieldOf("logo");
  return <Several>{field.kind === "pick" && field.of.map((id) => <Pick key={id} on={value === id} onClick={() => void saveSetting("logo", id)}>{id !== "none" && <Mark id={String(id)} className="size-4.5" />}{choiceOf("logo", id)}</Pick>)}</Several>;
}

function TabOrder() {
  const { t } = useTranslation("settings");
  const order = usePref("tab_order");
  const reset = () => savePrefs({ tab_order: [] }).then(() => notify(t("tabOrder.done")), notifyFailure);
  return <SetButton disabled={!Array.isArray(order) || !order.length} data-testid="tab-order-reset" onClick={() => void reset()}>{t("tabOrder.reset")}</SetButton>;
}

function TableLayouts() {
  const { t } = useTranslation("settings");
  const tables = useArranged();
  const reset = async () => {
    if (!await ask({ title: t("tables.ask"), body: t("tables.what"), confirm: t("tables.confirm") })) return;
    try { await api.post("/api/config-backups"); } catch (e) { return notifyWarning(t("reset.noCopy", { reason: (e as Error).message })); }
    void reloadConfigCopies();
    await resetLayouts(tables).then(() => notify(t("tables.done")), notifyFailure);
  };
  return <SetButton disabled={!tables.length} title={tables.length ? undefined : t("tables.none")} data-testid="tables-reset" onClick={() => void reset()}>{t("tables.button")}</SetButton>;
}

/** The colour is saved once it rests, not on every step while it is chosen. */
function ChipColour() {
  const { t } = useTranslation("settings");
  const { value } = useValue("retention_chip_color");
  const [typed, setTyped] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const choose = (colour: string) => {
    setTyped(colour);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void saveSetting("retention_chip_color", colour).then(() => setTyped(null)), 400);
  };
  return <input type="color" value={typed ?? String(value)} aria-label={t("labels.retention_chip_color")} className="h-8 w-10 rounded-md border border-bd bg-surface2" onChange={(e) => choose(e.target.value)} />;
}

/** A small mark beside the KopiaLens name, shown or not. */
function Badge({ name }: { name: "show_pro_badge" | "show_beta_badge" }) {
  const { t } = useTranslation("settings");
  const isShown = useValue(name).value !== false;
  return <SetButton aria-pressed={isShown} data-testid={`set-${name}`} className={cn(!isShown && "text-muted")} onClick={() => void saveSetting(name, !isShown)}>{t(isShown ? "shown" : "hidden")}</SetButton>;
}

export function Appearance() {
  const { value: chips } = useValue("retention_chips");
  const plain: readonly Key[] = ["panel_layout", "hide_overdue", "docs_view", "policy_layout", "policy_leave", "repo_labels", "repo_status", "repo_chip_click"];
  return (
    <>
      <Row name="theme" stacked><Themes /></Row>
      <Row name="density" also={["density_pct", "density_space"]} stacked><Density /></Row>
      <Row name="font" stacked><Fonts /></Row>
      <Row name="file_icons" stacked><FileIcons /></Row>
      <Row name="sort_arrows" />
      <Row name="tab_motion" />
      <Row name="tab_order"><TabOrder /></Row>
      <Row name="table_align" />
      <Row name="table_layouts"><TableLayouts /></Row>
      {plain.map((name) => <Row key={name} name={name} />)}
      <Row name="logo" stacked><Logos /></Row>
      <Row name="retention_chips" also={chips === "custom" ? ["retention_chip_color"] : []}>
        <span className="flex items-center gap-2">{chips === "custom" && <ChipColour />}<Setting name="retention_chips" /></span>
      </Row>
      <Row name="show_pro_badge"><Badge name="show_pro_badge" /></Row>
      <Row name="show_beta_badge"><Badge name="show_beta_badge" /></Row>
    </>
  );
}
