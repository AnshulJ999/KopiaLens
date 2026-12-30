import { Popover } from "@base-ui/react/popover";
import { CaretDown, X } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { Input, LateInput } from "@/ui/parts";
import type { SearchView } from "./data";
import type { InStep } from "./step";

export interface FilterProps {
  view: SearchView;
  change: (change: Partial<SearchView>) => void;
  /** Only files first backed up in this many days; saved, unlike the others. */
  recent: string;
  setRecent: (days: string) => void;
  /** Typed filters that no box has. */
  others?: InStep["others"];
}

const RECENT = ["1", "7", "30"] as const;
const SMALL = "h-7 bg-surface text-xs phone:h-10";

const Line = ({ label, children }: { label: string; children: ReactNode }) => (
  <div className="flex items-center gap-2 phone:flex-wrap"><span className="w-28 shrink-0 text-muted phone:w-full">{label}</span>{children}</div>
);

interface Chip {
  id: string;
  name: string;
  value: string;
  clear: () => void;
}

/** The filters behind "More filters" that are on. */
export function useFilterChips({ view: v, change, recent, setRecent, others = [] }: FilterProps): Chip[] {
  const { t } = useTranslation("search");
  const range = (from: string, to: string) => (from && to ? t("filters.between", { from, to }) : from ? t("filters.from", { value: from }) : t("filters.until", { value: to }));
  const day = (text: string) => text && format.day(text);
  // "1 MB" says more than "0.001 GB"
  const gb = (text: string) => (Number(text) > 0 ? format.size(Number(text) * 1e9).replace(/\.0+(?=\s)/, "") : text);
  const chips: (Chip | false)[] = [
    v.ext !== "" && { id: "ext", name: t("filters.chip.ext"), value: v.ext, clear: () => change({ ext: "" }) },
    v.hide !== "" && { id: "hide", name: t("filters.chip.hide"), value: v.hide, clear: () => change({ hide: "" }) },
    recent !== "" && { id: "recent", name: t("filters.chip.recent"), value: t(`filters.recentShort.${RECENT.find((r) => r === recent) ?? "30"}`), clear: () => setRecent("") },
    (v.minGb || v.maxGb) !== "" && { id: "size", name: t("filters.chip.size"), value: range(gb(v.minGb), gb(v.maxGb)), clear: () => change({ minGb: "", maxGb: "" }) },
    (v.from || v.to) !== "" && { id: "seen", name: t("filters.chip.seen"), value: range(day(v.from), day(v.to)), clear: () => change({ from: "", to: "" }) },
    v.versions !== "" && { id: "versions", name: t("filters.chip.versions"), value: t("filters.from", { value: v.versions }), clear: () => change({ versions: "" }) },
    v.shared !== "" && { id: "shared", name: t("filters.chip.shared"), value: t("filters.paths", { count: Number(v.shared) }), clear: () => change({ shared: "" }) },
  ];
  return [...chips.filter((c) => c !== false), ...others.map(({ filter: { name, not, text, from }, clear }) => ({ id: `typed-${from}`, name: not ? `-${name}` : name, value: text, clear }))];
}

const CHIP = "inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full border border-bd bg-surface2 pr-1 pl-2.5 text-(length:--fs-xs) whitespace-nowrap";
const Clear = ({ label, onClick }: { label: string; onClick: () => void }) => (
  <button type="button" title={label} aria-label={label} onClick={onClick} className="tap grid size-4 place-items-center rounded-full text-muted hover:text-fg"><X size={11} /></button>
);

export function FilterChips({ chips }: { chips: readonly Chip[] }) {
  const { t } = useTranslation("search");
  return (
    <span className="inline-flex shrink-0 gap-1" data-testid="filter-chips">
      {chips.map((c) => <span key={c.id} className={CHIP}><span className="font-medium text-muted">{c.name}</span>{c.value}<Clear label={t("filters.clearOne", { filter: c.name })} onClick={c.clear} /></span>)}
    </span>
  );
}

/** All of them as one, for when there is no room. */
export function FilterCount({ chips, onClear }: { chips: readonly Chip[]; onClear: () => void }) {
  const { t } = useTranslation("search");
  return <span className={CHIP} title={chips.map((c) => `${c.name} ${c.value}`).join(" · ")}>{t("filters.count", { count: chips.length })}<Clear label={t("filters.clearAll")} onClick={onClear} /></span>;
}

export function MoreFilters({ view, change, recent, setRecent, onClear }: FilterProps & { onClear: () => void }) {
  const { t } = useTranslation("search");
  const text = (name: "ext" | "hide" | "minGb" | "maxGb" | "versions" | "shared", rest: { label: string; hint?: string; tip?: string; className: string; number?: "any" | "whole" }) => (
    <LateInput value={view[name]} onCommit={(next) => change({ [name]: next.trim() })} aria-label={rest.label} placeholder={rest.hint} title={rest.tip} spellCheck={false}
      {...(rest.number && { type: "number", min: 0, step: rest.number === "any" ? 0.1 : 1 })} className={`${SMALL} ${rest.className}`} data-testid={`filter-${name}`} />
  );
  return (
    <Popover.Root>
      <Popover.Trigger render={<Button data-testid="more-filters" className="data-popup-open:border-fg data-popup-open:bg-sel">{t("filters.more")}<CaretDown size={12} className="text-muted" /></Button>} />
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="start" sideOffset={4} collisionPadding={8} className="z-40">
          <Popover.Popup aria-label={t("filters.title")} className="kl-pop w-[28rem] max-w-(--available-width) space-y-2 rounded-lg border border-bd bg-surface p-3 text-xs shadow-lg outline-none">
            <Line label={t("filters.only")}>
              {text("ext", { label: t("filters.onlyTip"), tip: t("filters.onlyTip"), hint: t("filters.onlyHint"), className: "w-28" })}
              <span className="text-muted">{t("filters.hide")}</span>
              {text("hide", { label: t("filters.hideTip"), tip: t("filters.hideTip"), hint: t("filters.hideHint"), className: "w-28" })}
            </Line>
            <Line label={t("filters.recent")}>
              <select value={recent} onChange={(e) => setRecent(e.target.value)} title={t("filters.recentTip")} aria-label={t("filters.recent")} className={`${SMALL} rounded-md border border-bd px-2`}>
                <option value="">{t("filters.recentAs.any")}</option>
                {RECENT.map((days) => <option key={days} value={days}>{t(`filters.recentAs.${days}`)}</option>)}
              </select>
            </Line>
            <Line label={t("filters.size")}>
              {text("minGb", { label: `${t("filters.size")} ${t("filters.min")}`, hint: t("filters.min"), className: "w-20", number: "any" })}<span>–</span>
              {text("maxGb", { label: `${t("filters.size")} ${t("filters.max")}`, hint: t("filters.max"), className: "w-20", number: "any" })}
            </Line>
            <Line label={t("filters.seen")}>
              <Input type="date" value={view.from} onChange={(e) => change({ from: e.target.value })} aria-label={t("filters.seenFrom")} className={`${SMALL} w-34`} /><span>–</span>
              <Input type="date" value={view.to} onChange={(e) => change({ to: e.target.value })} aria-label={t("filters.seenTo")} className={`${SMALL} w-34`} />
            </Line>
            <Line label={t("filters.atLeast")}>
              {text("versions", { label: t("filters.versions"), hint: "0", className: "w-16", number: "whole" })}{t("filters.versions")}
              {text("shared", { label: t("filters.sharedTip"), tip: t("filters.sharedTip"), hint: "2", className: "ml-2 w-16", number: "whole" })}{t("filters.shared")}
            </Line>
            <div className="flex justify-end"><Button look="quiet" onClick={onClear}>{t("filters.clear")}</Button></div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
