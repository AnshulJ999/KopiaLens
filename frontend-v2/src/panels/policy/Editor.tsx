import { Cards, Rows } from "@phosphor-icons/react";
import { type RefObject, useEffect, useEffectEvent, useRef } from "react";
import { useTranslation } from "react-i18next";
import { GLOBAL, targetOf } from "@/data/policies";
import { showCommand } from "@/panels/command/CommandPanel";
import { usePolicyName } from "@/panels/exclude/names";
import { savePrefs, usePref } from "@/state/prefs";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notifyFailure } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Callout, Note } from "@/ui/parts";
import { Settling } from "@/ui/Settling";
import { changeDraft, countOf, openSection, type Section, SECTIONS, useSection } from "./drafts";
import { Folding } from "./Rules";
import { SectionBody } from "./Sections";
import type { Editing } from "./useEditing";
import { useSummary, valueAt } from "./values";

export const useIsOnePage = (): boolean => usePref("policy_layout") === "scroll";

export function LayoutSwitch() {
  const { t } = useTranslation("policy");
  const onePage = useIsOnePage();
  return <IconButton icon={onePage ? Cards : Rows} label={t(onePage ? "layout.toTabs" : "layout.toPage")} data-testid="policy-layout" onClick={() => void savePrefs({ policy_layout: onePage ? "tabs" : "scroll" }).catch(notifyFailure)} />;
}

function Summary({ e }: { e: Editing }) {
  const { t } = useTranslation(["policy", "sources"]);
  const policyName = usePolicyName(e.repo);
  const { retention, schedule } = useSummary();
  const { repo, target, resolved, detail, draft } = e;
  const isGlobal = target === GLOBAL;
  const [, above] = resolved?.chain ?? [];
  const parent = above === undefined || isGlobal ? null : targetOf(above);
  const compressor = valueAt(resolved?.effective, "compression.compressorName") as string | undefined;
  const inherited = detail?.rules.inherited.length ?? 0;
  const line = resolved && [
    retention(resolved), schedule(resolved), t("rules.own", { count: (detail?.rules.own.length ?? 0) + draft.add.length }) + (inherited ? ` · ${t("summary.inherited", { count: inherited })}` : ""),
    valueAt(resolved.effective, "compression") === undefined ? "" : compressor && compressor !== "none" ? t("summary.compression", { name: compressor }) : t("summary.noCompression"),
  ].filter(Boolean).join(" · ");
  const canRemove = !isGlobal && !!detail && Object.keys(detail.defined).length > 0 && !draft.delete_policy;
  return (
    <div className="rounded-md border border-bd bg-surface px-3 py-2" data-testid="policy-summary">
      <div className="flex flex-wrap items-center gap-2">
        <h2 translate="no" className="min-w-64 flex-1 font-medium break-all phone:basis-full">{isGlobal ? t("globalPolicy") : policyName(target)}</h2>
        {e.isNew ? <Pill>{t("newNotSaved")}</Pill> : !e.isDefined && e.overview && <Pill>{t("summary.undefined")}</Pill>}
        {parent && <button type="button" className="kl-pill tap underline" onClick={() => e.go(parent)}>{t("summary.parent", { policy: policyName(parent) })}</button>}
        {!!resolved?.inheritors.length && <Pill>{t("summary.inheritors", { count: resolved.inheritors.length })}</Pill>}
        {canRemove && <Button look="quiet" onClick={() => changeDraft(repo, target, () => ({ delete_policy: true }))}>{t("removePolicy")}</Button>}
        <Button look="quiet" onClick={() => void showCommand(repo, "policy", target)}>{t("sources:command.open")}</Button>
      </div>
      {!isGlobal && <Note className="break-all"><span translate="no">{target}</span></Note>}
      <Note className="mt-0.5">{line}</Note>
      {draft.delete_policy && <Callout className="mt-2 flex items-center gap-2"><span className="flex-1">{t("removing")}</span><Button look="quiet" className="h-5.5" onClick={() => changeDraft(repo, target, () => ({ delete_policy: false }))}>{t("undo")}</Button></Callout>}
    </div>
  );
}

/** A section on the page, by its place in this editor: another one, in a tab behind or a window above, has the same sections. */
const partIn = (editor: HTMLElement | null, section: Section) => editor?.querySelector<HTMLElement>(`[data-section="${section}"]`);
/** The part that scrolls around an element. */
const scrollerOf = (element: HTMLElement | null): HTMLElement | null => {
  for (let at = element?.parentElement; at; at = at.parentElement) if (/auto|scroll/.test(getComputedStyle(at).overflowY)) return at;
  return null;
};

/** On one page, the strip follows what is at the top. */
function useFollow(body: RefObject<HTMLElement | null>, on: boolean): void {
  const follow = useEffectEvent((scroller: HTMLElement) => {
    const top = scroller.getBoundingClientRect().top + 90;
    const passed = SECTIONS.filter((s) => { const part = partIn(body.current, s); return part && part.getBoundingClientRect().top <= top; });
    openSection(passed.at(-1) ?? "exclusions");
  });
  useEffect(() => {
    const scroller = on ? scrollerOf(body.current) : null;
    if (!scroller) return;
    const listen = () => follow(scroller);
    scroller.addEventListener("scroll", listen, { passive: true });
    return () => scroller.removeEventListener("scroll", listen);
  }, [body, on]);
}

/** Everything about one policy, in tabs or on one page. */
export function Editor({ e }: { e: Editing }) {
  const { t } = useTranslation("policy");
  const onePage = useIsOnePage();
  const section = useSection((s) => s.section);
  const body = useRef<HTMLDivElement>(null);
  useFollow(body, onePage);
  const { fields, ...rest } = e.draft;
  const changes = (id: Section): number => (id === "exclusions" ? countOf({ ...rest, fields: {} }) : Object.keys(fields).filter((path) => e.meta?.fields.find((f) => f.path === path)?.section === id).length);
  const open = (id: Section) => {
    openSection(id);
    if (onePage) partIn(body.current, id)?.scrollIntoView({ block: "start", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  };
  return (
    <div ref={body} className="@container space-y-3">
      <Summary e={e} />
      {e.failed && !e.resolved && <Callout role="alert">{t("cantLoad", { reason: e.failed })}</Callout>}
      <div role="tablist" className="sticky -top-px z-10 flex gap-0.5 overflow-x-auto border-b border-bd bg-canvas pt-px">
        {SECTIONS.map((id) => (
          <button key={id} type="button" role="tab" aria-selected={section === id} data-testid={`subtab-${id}`} onClick={() => open(id)}
            className={cn("flex shrink-0 items-center gap-1.5 border-b-2 border-transparent px-3 py-1.75 text-[0.78125rem] text-muted -outline-offset-2 touch:py-3 @max-lg:px-1.5", section === id && "border-fg font-semibold text-fg")}>
            {t(`section.${id}`)}{changes(id) > 0 && <span className="text-(length:--fs-xs) font-semibold text-warn">{changes(id)}</span>}
          </button>
        ))}
      </div>
      {onePage ? SECTIONS.map((id) => <section key={id} data-section={id} className="scroll-mt-12 rounded-md border border-bd bg-surface p-3"><Folding id={id} title={t(`section.${id}`)} className="text-sm"><SectionBody section={id} e={e} /></Folding></section>)
        : <div role="tabpanel" className="rounded-md border border-bd bg-surface p-3"><Settling id={section}><SectionBody section={section} e={e} /></Settling></div>}
    </div>
  );
}
