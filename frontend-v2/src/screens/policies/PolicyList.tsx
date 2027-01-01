import { type KeyboardEvent, type PointerEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { GLOBAL, type Overview } from "@/data/policies";
import { usePolicyName } from "@/panels/exclude/names";
import { countOf, useCreated, useDrafts } from "@/panels/policy/drafts";
import { listed } from "@/panels/policy/targets";
import { recall, remember } from "@/state/browser";
import { cn } from "@/ui/cn";
import { Pill } from "@/ui/panel/parts";

interface Props {
  repo: string;
  overview: Overview;
  filter: string;
  open: string | null;
  onOpen: (target: string) => void;
  /** The ones that are picked while several are edited together. */
  picked: readonly string[] | null;
  onPick: (target: string) => void;
}

const INDENT = 12;

/** Every policy of a repository: Global, the sources under the folders they are in, and the others. */
export function PolicyList({ repo, overview, filter, open, onOpen, picked, onPick }: Props) {
  const { t } = useTranslation("policy");
  const policyName = usePolicyName(repo);
  const drafts = useDrafts(repo);
  const created = useCreated(repo);
  const wanted = filter.trim().toLowerCase();
  const isWanted = (target: string) => !wanted || policyName(target).toLowerCase().includes(wanted) || target.toLowerCase().includes(wanted);
  const others = (kind: "folder" | "computer") => overview.others.filter((o) => o.kind === kind && isWanted(o.target)).map((o) => ({ target: o.target, depth: 0, rules: o.rule_count }));
  const known = new Set([...overview.sources.map((s) => s.source), ...overview.others.map((o) => o.target)]);
  const groups = [
    { title: "", rows: [{ target: GLOBAL, depth: 0, rules: overview.global.rule_count }, ...listed(overview).filter((p) => isWanted(p.target))] },
    { title: t("list.folders"), rows: others("folder") }, { title: t("list.computers"), rows: others("computer") },
    { title: t("newNotSaved"), rows: created.filter((target) => !known.has(target)).map((target) => ({ target, depth: 0, rules: null })) },
  ];
  return groups.map(({ title, rows }) => rows.length > 0 && (
    <div key={title}>
      {title && <h3 className="px-2 pt-2 pb-1 text-(length:--fs-xs) text-muted">{title}</h3>}
      <ul>
        {rows.map(({ target, depth, rules }) => {
          const draft = drafts[target];
          const isGlobal = target === GLOBAL;
          const name = isGlobal ? t("globalPolicy") : policyName(target);
          const isPicked = !!picked?.includes(target);
          return (
            <li key={target} className="border-b border-bd-soft">
              <button type="button" data-row={target} aria-current={!picked && open === target ? "true" : undefined} aria-pressed={picked ? isPicked : undefined} disabled={!!picked && isGlobal} title={isGlobal ? t("list.globalTip") : target}
                onClick={() => (picked ? onPick(target) : onOpen(target))} className={cn("flex w-full items-center gap-1.5 px-2 py-1.75 text-left text-xs disabled:opacity-50 touch:min-h-11", !picked && open === target ? "bg-sel" : "hover:bg-hover")}>
                {picked ? <input type="checkbox" checked={isPicked} readOnly tabIndex={-1} aria-hidden className="pointer-events-none" /> : <span aria-hidden className={cn("size-1.5 shrink-0 rounded-full", draft && "bg-warn")} />}
                <span translate="no" className={cn("min-w-0 flex-1 truncate", isGlobal && "font-medium")} style={{ paddingLeft: depth * INDENT }}>{name}</span>
                {!picked && draft && <Pill tone="warn" tip={t("list.unsavedTip")}>{countOf(draft)}</Pill>}{rules !== null && <Pill>{t("rules.count", { count: rules })}</Pill>}
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  ));
}

const USUAL = 288;
const within = (width: number) => Math.max(220, Math.min(720, width));

/** How wide the list is; dragged, or moved with the arrow keys, and remembered in this browser. */
export function useListWidth() {
  const { t } = useTranslation("policy");
  const [width, setWidth] = useState(() => within(Number(recall("kl-pol-rail", "")) || USUAL));
  const [from, setFrom] = useState<{ x: number; width: number } | null>(null);
  const keep = (next: number) => { setWidth(next); remember("kl-pol-rail", String(next)); };
  const handle = (
    // A separator that can be moved is a control.
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <hr aria-orientation="vertical" aria-label={t("list.resize")} aria-valuenow={width} aria-valuemin={220} aria-valuemax={720} title={t("list.resizeTip")}
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
      tabIndex={0} onDoubleClick={() => keep(USUAL)}
      onPointerDown={(e: PointerEvent<HTMLHRElement>) => { e.currentTarget.setPointerCapture(e.pointerId); setFrom({ x: e.clientX, width }); }}
      onPointerMove={(e) => { if (from) setWidth(within(from.width + e.clientX - from.x)); }} onPointerUp={() => { if (from) keep(width); setFrom(null); }}
      onKeyDown={(e: KeyboardEvent) => { const step = { ArrowLeft: -24, ArrowRight: 24 }[e.key]; if (step) { e.preventDefault(); keep(within(width + step)); } }}
      className="m-0 h-auto w-1.5 shrink-0 cursor-col-resize touch-none rounded-sm border-0 hover:bg-bd focus-visible:bg-bd" />
  );
  return { width, handle };
}
