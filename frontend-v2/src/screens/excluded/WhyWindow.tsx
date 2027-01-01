import { Popover } from "@base-ui/react/popover";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { create } from "zustand";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { showBackUp } from "@/panels/excluded/BackUp";
import { showExcludedDetails } from "@/panels/excluded/Details";
import { showPolicy } from "@/panels/policy/PolicyPanel";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Input, Note } from "@/ui/parts";
import { type Reasons, reasonsQuery, whyQuery } from "./data";
import type { Row } from "./table";
import { inWords, ofFile, type Place, placesOf } from "./why";

interface Asked { repo: string; row: Row; from: DOMRect }
const useAsked = create<{ asked: Asked | null }>()(() => ({ asked: null }));
const close = () => useAsked.setState({ asked: null });
/** Says beside a row why it isn't backed up. `from`: where the click was. */
export const showWhy = (repo: string, row: Row, from: DOMRect): void => useAsked.setState({ asked: { repo, row, from } });

type Reason = Pick<Reasons["reasons"][number], "kind" | "rule" | "files" | "bytes" | "repos">;

/** From this many on there is a box to find one, and each takes a single line. */
const MANY = 7;

/** The policy a rule stands in: that of the open repository, if it has the rule. */
function openRule(repo: string, places: readonly Place[]): void {
  const place = places.find((p) => p.repo === repo && p.policy) ?? places.find((p) => p.policy);
  if (!place?.policy) return;
  close();
  showPolicy(place.repo, place.policy);
}

function Line({ repo, reason, most, dense }: { repo: string; reason: Reason; most: number; dense: boolean }) {
  const { t } = useTranslation(["excluded", "files"]);
  const places = placesOf(reason.repos);
  const where = [...new Set(places.map((p) => p.file ?? p.name))].join(", ");
  const files = t("files:count", { count: reason.files, shown: format.count(reason.files) });
  const about = reason.kind === "cache" ? t("excluded:why.cacheAbout") : where && t("excluded:reason.ruleIn", { where });
  const canOpen = places.some((p) => p.policy);
  const bar = <span aria-hidden className="block h-1 overflow-hidden rounded-full bg-bd-soft"><span className="block h-full rounded-full bg-accent-solid" style={{ width: `${Math.max(0.6, most ? (reason.bytes / most) * 100 : 0)}%` }} /></span>;
  const name = <span translate={reason.kind === "rule" ? "no" : undefined} title={inWords(reason)} className={cn("block truncate", reason.kind === "rule" && "font-mono text-[0.71875rem]")}>{inWords(reason)}</span>;
  const size = <b className="shrink-0 text-right font-medium tabular-nums">{format.size(reason.bytes)}</b>;
  if (dense) {
    const inside = <><span className="min-w-0 flex-1 space-y-0.5">{name}{bar}</span><span className="w-28 shrink-0 truncate text-(length:--fs-xs) text-muted" title={where}>{where}</span><span className="w-17 shrink-0 text-right">{size}</span></>;
    const look = "flex w-full items-center gap-3 px-3.5 py-1.5 text-left text-xs";
    return (
      <li data-testid="why-reason" title={[files, about].filter(Boolean).join(" · ")} className="border-t border-bd-soft">
        {canOpen ? <button type="button" aria-label={t("excluded:why.openPolicyOf", { rule: inWords(reason) })} className={cn(look, "hover:bg-hover")} onClick={() => openRule(repo, places)}>{inside}</button> : <div className={look}>{inside}</div>}
      </li>
    );
  }
  return (
    <li data-testid="why-reason" className="space-y-1 border-t border-bd-soft px-3.5 py-2 text-xs">
      <div className="flex items-baseline gap-2"><span className="min-w-0 flex-1">{name}</span>{size}</div>
      {bar}
      <div className="flex gap-2 text-(length:--fs-xs) text-muted">
        <span className="min-w-0 flex-1 truncate">{[files, about].filter(Boolean).join(" · ")}</span>
        {canOpen && <button type="button" className="tap shrink-0 underline underline-offset-2 hover:text-fg" onClick={() => openRule(repo, places)}>{t("excluded:why.openPolicy")}</button>}
      </div>
    </li>
  );
}

/** What is only waiting for the next backup. */
function Waiting({ row }: { row: Row }) {
  const { t } = useTranslation(["excluded", "files"]);
  const some = (["new", "changed"] as const).flatMap((state) => {
    const [files, bytes] = row.folder ? row.states?.[state] ?? [0, 0] : row.state === state ? [1, row.total] : [0, 0];
    return files ? [{ short: t(`excluded:backUp.waits.${state}`, { size: format.size(bytes) }), files: `${t(`excluded:why.waits.${state}`)}: ${t("files:count", { count: files, shown: format.count(files) })}` }] : [];
  });
  return some.length > 0 && <p data-testid="why-waits" title={some.map((s) => s.files).join("\n")} className="border-t border-bd px-3.5 py-2 text-(length:--fs-xs) text-muted">{t("excluded:backUp.waits.line", { parts: some.map((s) => s.short).join(", ") })}</p>;
}

function Body({ repo, row }: { repo: string; row: Row }) {
  const { t } = useTranslation(["excluded", "drives"]);
  const [find, setFind] = useState("");
  const own = row.folder ? null : ofFile(row);
  const hasReasons = row.folder ? (row.reasons?.count ?? 0) > 0 : own !== null;
  const folder = useTabQuery({ ...reasonsQuery(repo, row.path, row.drive), enabled: row.folder && hasReasons });
  const file = useTabQuery({ ...whyQuery(repo, row), enabled: !row.folder && hasReasons });
  const { error, data } = row.folder ? folder : file;
  const all: Reason[] = own ? (file.data ? [{ ...own, files: 1, bytes: row.total, repos: own.kind === "rule" ? file.data.repos : [] }] : []) : folder.data?.reasons ?? [];
  const wanted = find.trim().toLowerCase();
  const shown = wanted ? all.filter((r) => `${inWords(r)}\n${placesOf(r.repos).map((p) => p.file ?? p.name).join("\n")}`.toLowerCase().includes(wanted)) : all;
  const isMany = all.length >= MANY;
  const without = data?.without.map((w) => w.name ?? w.repo) ?? [];
  return (
    <>
      <div className="flex items-baseline gap-3 px-3.5 pt-2.5 pb-2">
        <div className="min-w-0 flex-1">
          <Popover.Title className="text-sm font-medium">{row.excluded ? t("excluded:why.of", { size: format.size(row.excluded) }) : t(row.state === "changed" || row.states?.changed ? "excluded:why.changedTitle" : "excluded:why.title")}</Popover.Title>
          <p translate="no" className="text-(length:--fs-xs) break-all text-muted">{row.path}</p>
        </div>
        {all.length > 1 && <span className="shrink-0 text-xs text-muted">{wanted ? t("excluded:reason.found", { found: shown.length, count: all.length }) : t("excluded:reason.count", { count: all.length })}</span>}
      </div>
      {isMany && <div className="px-3.5 pb-2"><Input type="search" value={find} onChange={(e) => setFind(e.target.value)} placeholder={t("excluded:why.find")} aria-label={t("excluded:why.find")} data-testid="why-find" className="h-7 w-full text-xs" /></div>}
      {hasReasons && !data && !error && <Note aria-live="polite" className="border-t border-bd-soft px-3.5 py-2">{t("excluded:why.looking")}</Note>}
      {error && <Note role="alert" className="border-t border-bd-soft px-3.5 py-2 text-danger">{t("excluded:why.failed", { reason: error.message })}</Note>}
      {shown.length > 0 && <ul data-testid="why-list" className="min-h-0 overflow-y-auto overscroll-contain">{shown.map((r) => <Line key={`${r.kind} ${r.rule ?? ""}`} repo={repo} reason={r} most={all[0]?.bytes ?? 0} dense={isMany} />)}</ul>}
      {wanted !== "" && !shown.length && <Note className="border-t border-bd-soft px-3.5 py-2">{t("excluded:why.noneFound", { text: find.trim() })}</Note>}
      {all.some((r) => r.kind === "missed") && !isMany && <Note className="border-t border-bd-soft px-3.5 py-2">{t("excluded:why.missedAbout")}</Note>}
      <Waiting row={row} />
      {without.length > 0 && <Note className="border-t border-bd-soft px-3.5 py-2 text-warn">{t("drives:without.rules", { names: without.join(", ") })}</Note>}
      <div className="flex items-center gap-2 border-t border-bd px-3.5 py-2">
        {!row.computer && <Button data-testid="why-back-up" onClick={() => { close(); showBackUp(repo, row); }}>{t("excluded:actions.backUp")}</Button>}
        <Button look="quiet" className="ml-auto" onClick={() => { close(); showExcludedDetails(repo, row); }}>{t("excluded:why.details")}</Button>
      </div>
    </>
  );
}

/** The window beside the row that was clicked. It lies over everything else and goes when something else is clicked. */
export function WhyWindow() {
  const asked = useAsked((s) => s.asked);
  const from = asked?.from;
  // The table moves away under it
  useEffect(() => {
    if (!from) return;
    const onScroll = (e: Event) => { if (!(e.target instanceof Element) || !e.target.closest("[data-testid=why]")) close(); };
    window.addEventListener("scroll", onScroll, true);
    return () => window.removeEventListener("scroll", onScroll, true);
  }, [from]);
  useEffect(() => close, []);
  return (
    <Popover.Root open={asked !== null} onOpenChange={(open) => { if (!open) close(); }}>
      <Popover.Portal>
        <Popover.Positioner anchor={from && { getBoundingClientRect: () => from }} side="bottom" align="start" sideOffset={5} collisionPadding={10} className="z-50">
          <Popover.Popup data-testid="why" className="kl-pop flex max-h-[min(31rem,var(--available-height))] w-[26rem] max-w-(--available-width) flex-col rounded-lg border border-bd bg-surface shadow-lg outline-none">
            {asked && <Body key={asked.row.drive + asked.row.path} repo={asked.repo} row={asked.row} />}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
