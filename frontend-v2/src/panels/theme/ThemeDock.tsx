import { ArrowCounterClockwise, DotsThree, X } from "@phosphor-icons/react";
import { type ReactNode, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { changePaint, colourNow, keepOwn, type OwnTheme, ownFrom, paintOf, setTheme, shownTheme, swatchNow, THEMES, themeOf, useAppearance } from "@/look/appearance";
import { isHex } from "@/look/colour";
import { type Colour, COLOURED, COLOURS, CORNERS, isSamePaint, type Paint, paintFrom, type Part, PARTS } from "@/look/paint";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { download } from "@/ui/download";
import { Help } from "@/ui/Help";
import { DropMenu } from "@/ui/menu/DropMenu";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { Pill, Section } from "@/ui/panel/parts";
import { Check, Segments } from "@/ui/parts";
import { closeThemeDock } from "./dock";

const MAIN = {
  light: ["#0f766e", "#2563eb", "#0284c7", "#4f46e5", "#7c3aed", "#be185d", "#b91c1c", "#c2410c", "#a16207", "#15803d"],
  dark: ["#2dd4bf", "#60a5fa", "#38bdf8", "#818cf8", "#a78bfa", "#f472b6", "#f87171", "#fb923c", "#fbbf24", "#4ade80"],
};
const SELECT = "h-7 min-w-0 flex-1 rounded-md border border-bd bg-surface2 px-1.5 text-xs phone:h-10 phone:text-base";
const OWN = "own";
/** What a file with a theme says it is. */
const KIND = "kopialens-theme";

const Colouring = ({ value, label, onChange, className }: { value: string; label: string; onChange: (hex: string) => void; className?: string }) => (
  <input type="color" value={value} aria-label={label} title={label} onChange={(e) => onChange(e.target.value)} className={cn("h-7 w-9 shrink-0 cursor-pointer rounded-md border border-bd bg-surface2 p-0.5 phone:h-10 phone:w-12", className)} />
);
const Line = ({ name, children }: { name: string; children: ReactNode }) => <div className="flex items-center gap-2 text-xs"><span className="w-28 shrink-0">{name}</span>{children}</div>;

const newId = () => `own-${Math.random().toString(36).slice(2, 10).padEnd(8, "0")}`;

/** Saving, sharing, and taking back what was changed. */
function useKeeping(id: string, paint: Paint) {
  const { t } = useTranslation(["themes", "shell"]);
  const { own } = useAppearance();
  const theme = themeOf(id, own);
  const mine = own.find((o) => o.id === id);
  const name = mine?.name ?? t(`shell:themes.${theme.base.id}`);
  const askName = async (title: string, value: string, confirm: string) => String((await ask({ title, confirm, input: { label: t("themes:name"), value } }))?.value ?? "").trim();
  const add = (made: Omit<OwnTheme, "id">, settled: readonly string[]) => {
    const next: OwnTheme = { ...made, id: newId() };
    return keepOwn([...own, next], next.id, settled).then(() => notify(t("themes:saved", { name: next.name })), notifyFailure);
  };
  return {
    name, mine, base: theme.base, dark: theme.dark, isChanged: !isSamePaint(paint, theme.paint),
    saveNew: async () => {
      const chosen = await askName(t("themes:saveNew"), mine ? `${name} 2` : t("themes:mine", { name }), t("themes:save"));
      if (chosen) await add({ name: chosen, base: theme.base.id, paint, swatch: swatchNow }, [id]);
    },
    update: () => { if (mine) keepOwn(own.map((o) => (o.id === id ? { ...o, paint, swatch: swatchNow } : o)), id, [id]).then(() => notify(t("themes:saved", { name })), notifyFailure); },
    rename: async () => {
      const chosen = await askName(t("themes:rename"), name, t("themes:save"));
      if (chosen) await keepOwn(own.map((o) => (o.id === id ? { ...o, name: chosen } : o)), id, []).catch(notifyFailure);
    },
    remove: async () => {
      if (!await ask({ title: t("themes:remove", { name }), confirm: t("themes:removeNow"), danger: true })) return;
      await keepOwn(own.filter((o) => o.id !== id), theme.base.id, [id]).catch(notifyFailure);
    },
    exportFile: () => download(`${name.replace(/[^\p{L}\p{N} _-]/gu, "").trim() || KIND}.json`, JSON.stringify({ kind: KIND, version: 1, name, base: theme.base.id, paint }, null, 2), "application/json"),
    importFile: async (file: File) => {
      const read = await file.text().then((text) => JSON.parse(text) as Record<string, unknown>).catch(() => null);
      const [made] = read?.kind === KIND ? ownFrom([{ ...read, id: "own-fromfile" }]) : [];
      if (!made) return notifyWarning(t("themes:notATheme", { file: file.name }));
      await add({ name: made.name, base: made.base, paint: made.paint, swatch: made.swatch }, []);
    },
  };
}

/** The colours of a theme one by one. */
function EveryColour({ paint, change }: { paint: Paint; change: (part: Partial<Paint>) => void }) {
  const { t } = useTranslation("themes");
  const without = (colour: Colour) => { const { [colour]: _gone, ...rest } = paint.colours; return rest; };
  return (
    <div className="space-y-3 pt-2">
      {(Object.keys(COLOURS) as (keyof typeof COLOURS)[]).map((group) => (
        <div key={group} className="space-y-1">
          <h4 className="text-(length:--fs-xs) text-muted">{t(`groups.${group}`)}</h4>
          <div className="grid grid-cols-2 gap-x-3 gap-y-1">
            {COLOURS[group].map((colour) => {
              const own = paint.colours[colour];
              const shown = colourNow(colour);
              return (
                <div key={colour} className="flex min-w-0 items-center gap-1.5 text-xs">
                  <Colouring value={own ?? (isHex(shown) ? shown : "#888888")} label={t(`colours.${colour}`)} onChange={(hex) => change({ colours: { ...paint.colours, [colour]: hex } })} className="w-7" />
                  <span className={cn("min-w-0 flex-1 truncate", own && "font-medium")} title={t(`colours.${colour}`)}>{t(`colours.${colour}`)}</span>
                  {own && <IconButton icon={ArrowCounterClockwise} size={12} label={t("backTo", { name: t(`colours.${colour}`) })} className="h-6 w-6" onClick={() => change({ colours: without(colour) })} />}
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </div>
  );
}

/** Changes the look of the page while it stays in use beside it. */
export function ThemeDock() {
  const { t } = useTranslation(["themes", "shell", "common"]);
  const state = useAppearance();
  const id = shownTheme(state);
  const paint = paintOf(id, state);
  const keeping = useKeeping(id, paint);
  const { base, dark, mine, isChanged, name } = keeping;
  const file = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLElement>(null);
  useEffect(() => {
    const leave = (e: KeyboardEvent) => { if (e.key === "Escape" && e.target instanceof Node && box.current?.contains(e.target)) closeThemeDock(); };
    window.addEventListener("keydown", leave);
    return () => window.removeEventListener("keydown", leave);
  }, []);
  const change = (part: Partial<Paint>) => changePaint(id, paintFrom({ ...paint, ...part }), notifyFailure);
  // On a page without any colour, the button and the open tab take the first one on.
  const setMain = (accent: string) => change(accent
    ? { accent, ...(paint.button === "ink" && { button: "full" }), ...(paint.tab === "grey" && { tab: "soft" }) }
    : { accent, button: keeping.mine?.paint.button ?? base.paint.button, tab: keeping.mine?.paint.tab ?? base.paint.tab });
  const main = paint.accent || base.main;
  const colours = MAIN[dark ? "dark" : "light"];
  const part = (p: Part) => {
    const value = paint[p];
    const own = isHex(value);
    const label = t(`themes:parts.${p}`);
    return (
      <Line key={p} name={label}>
        <select autoComplete="off" value={own ? OWN : value} aria-label={label} data-testid={`theme-part-${p}`} className={SELECT} onChange={(e) => change({ [p]: e.target.value === OWN ? main : e.target.value })}>
          {PARTS[p].map((option) => <option key={option} value={option}>{t(`themes:options.${p}.${option}` as "themes:options.header.plain")}</option>)}
          {COLOURED.has(p) && <option value={OWN}>{t("themes:ownColour")}</option>}
        </select>
        {own && <Colouring value={value} label={`${label}: ${t("themes:ownColour")}`} onChange={(hex) => change({ [p]: hex })} />}
      </Line>
    );
  };
  return (
    <aside ref={box} aria-label={t("themes:title")} data-testid="theme-dock"
      className="kl-arrive fixed top-28 right-4 bottom-4 z-30 flex w-[21rem] flex-col overflow-hidden rounded-lg border border-bd bg-surface shadow-lg phone:inset-x-0 phone:top-auto phone:bottom-0 phone:max-h-[60vh] phone:w-auto phone:rounded-b-none">
      <header className="flex shrink-0 items-center gap-2 border-b border-bd px-3 py-2">
        <h2 className="flex-1 text-sm font-semibold">{t("themes:title")}</h2>
        <Help docs="settings#themes">{t("themes:help")}</Help>
        <IconButton icon={X} label={t("common:close")} data-testid="theme-close" onClick={closeThemeDock} />
      </header>
      <div className="min-h-0 flex-1 space-y-4 overflow-auto p-3">
        <div className="space-y-2">
          <div className="flex items-center gap-2">
            <select autoComplete="off" value={id} aria-label={t("shell:themes.title")} data-testid="theme-which" className={cn(SELECT, "h-8")} onChange={(e) => void setTheme(e.target.value).catch(notifyFailure)}>
              {([["light", false], ["dark", true]] as const).map(([side, isDark]) => <optgroup key={side} label={t(`themes:${side}`)}>{THEMES.filter((x) => x.dark === isDark).map((x) => <option key={x.id} value={x.id}>{t(`shell:themes.${x.id}`)}</option>)}</optgroup>)}
              {state.own.length > 0 && <optgroup label={t("themes:own")}>{state.own.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}</optgroup>}
            </select>
            {isChanged && <Pill tone="accent">{t("themes:changed")}</Pill>}
            <DropMenu align="end" button={<IconButton icon={DotsThree} label={t("themes:more")} data-testid="theme-menu" />} entries={[
              { id: "export", label: t("themes:export"), run: keeping.exportFile },
              { id: "import", label: t("themes:import"), run: () => file.current?.click() },
              ...(mine ? ["line" as const, { id: "rename", label: t("themes:rename"), run: () => void keeping.rename() }, { id: "remove", label: t("themes:removeEntry"), danger: true, run: () => void keeping.remove() }] : []),
            ]} />
            <input ref={file} type="file" accept=".json,application/json" hidden data-testid="theme-file" onChange={(e) => { const [chosen] = e.target.files ?? []; e.target.value = ""; if (chosen) void keeping.importFile(chosen); }} />
          </div>
          <div className="flex flex-wrap gap-1.5">
            {mine && <Button disabled={!isChanged} data-testid="theme-update" onClick={keeping.update}>{t("themes:update", { name })}</Button>}
            <Button data-testid="theme-save" onClick={() => void keeping.saveNew()}>{t("themes:saveNew")}…</Button>
            {isChanged && <Button look="quiet" data-testid="theme-reset" onClick={() => changePaint(id, null, notifyFailure)}>{t("themes:reset")}</Button>}
          </div>
        </div>
        <Section title={t("themes:main")}>
          <fieldset aria-label={t("themes:main")} className="flex flex-wrap items-center gap-1.5">
            {["", ...colours].map((hex) => (
              <button key={hex} type="button" title={hex || t("themes:themesOwn")} aria-label={hex || t("themes:themesOwn")} aria-pressed={paint.accent === hex} data-testid={`main-${hex || "own"}`} onClick={() => setMain(hex)}
                className={cn("tap size-6 rounded-full border border-bd", paint.accent === hex && "outline-2 outline-offset-1 outline-(--fg)")} style={{ background: hex || `linear-gradient(135deg, ${base.main} 50%, var(--surface) 50%)` }} />
            ))}
            <Colouring value={main} label={t("themes:ownColour")} onChange={setMain} />
          </fieldset>
        </Section>
        <Section title={t("themes:where")}><div className="space-y-1.5">{(Object.keys(PARTS) as Part[]).map(part)}</div></Section>
        <Section title={t("themes:shape")}>
          <Line name={t("themes:corners")}><Segments label={t("themes:corners")} value={String(CORNERS.find((c) => c === paint.corners) ?? 100)} onChoose={(c) => change({ corners: Number(c) })} choices={CORNERS.map((c) => ({ id: String(c), label: t(`themes:roundness.${c}`) }))} /></Line>
          <label className="flex items-center gap-2 text-xs"><Check checked={paint.strong} data-testid="theme-strong" onChange={(e) => change({ strong: e.target.checked })} />{t("themes:strong")}</label>
        </Section>
        <details data-testid="theme-colours" className="border-t border-bd pt-2.5">
          <summary className="cursor-pointer text-(length:--fs-sm) font-semibold select-none">{t("themes:every")}</summary>
          <EveryColour paint={paint} change={change} />
        </details>
      </div>
    </aside>
  );
}
