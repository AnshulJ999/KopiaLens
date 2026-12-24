import { CaretDown, CaretRight, PencilSimple } from "@phosphor-icons/react";
import { useQueries } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { folderOf } from "@/data/owners";
import { GLOBAL, ignoreFilesQuery, type RulePrice, rulePricesQuery, storedPricesQuery } from "@/data/policies";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useSettled } from "@/look/settled";
import { usePolicyName } from "@/panels/exclude/names";
import { savePrefs, usePref } from "@/state/prefs";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Fold } from "@/ui/Fold";
import { notifyFailure } from "@/ui/notice";
import { List, ListRow, Pill } from "@/ui/panel/parts";
import { Callout, Input, Note } from "@/ui/parts";
import { addRule, changeDraft, orderOf, removeRule, typeRules, undoAdd, undoRemove } from "./drafts";
import { showMatches } from "./Matches";
import type { Editing } from "./useEditing";

const SMALL = "h-5.5";
type State = "own" | "added" | "removed";
/** `nth`: a policy can hold the same rule more than once. */
interface Row { rule: string; state: State; price: RulePrice | undefined; nth: number }

/** What each rule keeps out: the nightly's figures, and for a small policy without them, worked out now. */
function usePrices({ repo, target, detail, draft }: Editing) {
  const own = detail?.rules.own ?? [];
  const stored = useTabQuery(storedPricesQuery(repo, target));
  const known = new Map(stored.data?.results.map((p) => [p.pattern, p]));
  const isMissing = own.some((rule) => known.get(rule)?.files === undefined);
  // At Global one question goes out to every source, so there the nightly's figures have to do.
  const live = useTabQuery({ ...rulePricesQuery(repo, target, own), enabled: target !== GLOBAL && !stored.isPending && own.length > 0 && isMissing });
  for (const p of live.data ?? []) known.set(p.pattern, p);
  const added = useQueries({ queries: draft.add.map((rule) => ({ ...rulePricesQuery(repo, target, [rule]), enabled: target !== GLOBAL })) });
  draft.add.forEach((rule, i) => { const [price] = added[i]?.data ?? []; if (price) known.set(rule, price); });
  return { known, at: stored.data?.stored ? stored.data.ts : null, error: live.error?.message ?? "", isMissing: target !== GLOBAL && isMissing, isWorking: live.isFetching, again: () => void live.refetch() };
}

function useRows({ detail, draft }: Editing, known: ReadonlyMap<string, RulePrice>): Row[] {
  const own = detail?.rules.own ?? [];
  const seen = new Map<string, number>();
  const row = (rule: string, state: State): Row => {
    const nth = seen.get(rule) ?? 0;
    seen.set(rule, nth + 1);
    return { rule, state, price: known.get(rule), nth };
  };
  const gone = own.filter((r) => draft.remove.includes(r)).map((r) => row(r, "removed"));
  if (draft.order) return [...draft.order.map((r) => row(r, own.includes(r) ? "own" : "added")), ...gone];
  return [...draft.add.map((r) => row(r, "added")), ...own.map((r) => row(r, draft.remove.includes(r) ? "removed" : "own"))];
}

/** A part that folds, remembered. */
export function Folding({ id, title, children, className }: { id: string; title: ReactNode; children: ReactNode; className?: string }) {
  const folded = (usePref("policy_folded") ?? []) as readonly string[];
  const isFolded = folded.includes(id);
  const Caret = isFolded ? CaretRight : CaretDown;
  const fold = () => savePrefs({ policy_folded: isFolded ? folded.filter((f) => f !== id) : [...folded, id] }).catch(notifyFailure);
  return (
    <>
      <button type="button" aria-expanded={!isFolded} onClick={() => void fold()} className={cn("flex w-full items-center gap-1 text-left font-medium touch:min-h-11", className)}><Caret size={14} className="text-muted" />{title}</button>
      <Fold open={!isFolded}><div className="pt-2">{children}</div></Fold>
    </>
  );
}

function AsText({ e, onDone }: { e: Editing; onDone: () => void }) {
  const { t } = useTranslation(["policy", "common"]);
  const own = e.detail?.rules.own ?? [];
  const [text, setText] = useState(() => orderOf(own, e.draft).join("\n"));
  return (
    <div className="space-y-2">
      <textarea rows={12} value={text} onChange={(ev) => setText(ev.target.value)} aria-label={t("rules.textLabel")} spellCheck={false} autoComplete="off" data-testid="rules-text"
        className="max-h-[calc(100vh-24rem)] w-full rounded-md border border-bd bg-surface2 px-2 py-1 font-mono text-xs phone:text-base" />
      <div className="flex items-center gap-2">
        <Note className="flex-1">{t("rules.onePerLine")}</Note><Button look="quiet" onClick={onDone}>{t("common:cancel")}</Button>
        <Button title={t("rules.addTip")} onClick={() => { typeRules(e.repo, e.target, own, text); onDone(); }}>{t("rules.apply")}</Button>
      </div>
    </div>
  );
}

/** Adds a rule, saying on the way what it would leave out. */
function AddRule({ e, own }: { e: Editing; own: readonly string[] }) {
  const { t } = useTranslation(["policy", "files"]);
  const { repo, target, draft } = e;
  const [typed, setTyped] = useState("");
  const rule = typed.trim();
  const isThere = draft.add.includes(rule) || own.includes(rule);
  const settled = useSettled(rule, 400);
  const isGlobal = target === GLOBAL;
  const { data } = useTabQuery({ ...rulePricesQuery(repo, target, [settled]), enabled: !isGlobal && settled !== "" });
  const price = rule && settled === rule ? data?.[0] : undefined;
  const add = () => {
    if (!rule || isThere) return;
    addRule(repo, target, rule);
    setTyped("");
  };
  return (
    <div className="space-y-1">
      <div className="flex items-center gap-2">
        <Input value={typed} onChange={(ev) => setTyped(ev.target.value)} onKeyDown={(ev) => { if (ev.key === "Enter") add(); }} placeholder={t("rules.addHint")} aria-label={t("rules.addLabel")} spellCheck={false} data-testid="rule-add" className="h-8 font-mono text-xs" />
        <Button className="h-8 phone:h-10" title={t("rules.addTip")} disabled={!rule || isThere} onClick={add}>{t("add")}</Button>
      </div>
      {isThere && <Note>{t("rules.already")}</Note>}
      {price?.error ? <Note className="text-danger">{price.error}</Note> : price && price.files > 0 && <Note>{t("rules.would", { files: t("files:count", { count: price.files, shown: format.count(price.files) }), size: format.size(price.bytes) })}</Note>}
      {!!price?.examples.length && <Note className="font-mono break-all">{t("rules.examples", { paths: price.examples.slice(0, 2).map((x) => x.path).join(", ") })}</Note>}
      {price?.files === 0 && !price.error && !isThere && <Note>{t("rules.matchesNothing")}</Note>}
      {isGlobal && rule && <Note>{t("rules.globalLater")}</Note>}
    </div>
  );
}

function IgnoreFiles({ e: { repo, target, isNew } }: { e: Editing }) {
  const { t } = useTranslation(["policy", "files"]);
  const { data } = useTabQuery({ ...ignoreFilesQuery(repo, target), enabled: !isNew });
  if (!data) return null;
  return (
    <div>
      <Folding id="ignore" className="text-xs" title={<>{t("ignore.title")} <span className="font-normal text-muted">{t("ignore.found", { count: data.files.length })}</span></>}>
        {!data.stored ? <Note>{t("ignore.notChecked")}</Note> : !data.files.length && <Note>{t("ignore.none")}</Note>}
        {!!data.stopped_early?.length && <Note className="mb-1 text-warn">{t("ignore.stoppedEarly", { folders: data.stopped_early.map(folderOf).join(", ") })}</Note>}
        {data.files.length > 0 && (
          <List className="max-h-65">
            {data.files.map((f) => (
              <ListRow key={f.path} className="flex-wrap">
                <span translate="no" className="min-w-0 flex-1 font-mono break-all">{f.path}</span>
                <span className="shrink-0 text-(length:--fs-xs) text-muted tabular-nums">{f.priced ? t("ignore.keepsOut", { rules: t("rules.count", { count: f.rule_count }), files: t("files:count", { count: f.files, shown: format.count(f.files) }), size: format.size(f.bytes) }) : t("rules.count", { count: f.rule_count })}</span>
                {!f.in_effect && <Pill tip={t("ignore.notUsedTip")}>{t("ignore.notUsed")}</Pill>}{!f.readable && <Pill tone="warn" tip={f.error ?? undefined}>{t("ignore.notReadable")}</Pill>}
                {f.rules.length > 0 && <span translate="no" className="w-full font-mono text-(length:--fs-xs) break-all text-muted">{f.rules.join("  ·  ")}</span>}
              </ListRow>
            ))}
          </List>
        )}
        <Note className="mt-1">{t("ignore.edit")}</Note>
      </Folding>
    </div>
  );
}

/** What a policy leaves out of the backups. */
export function Rules({ e }: { e: Editing }) {
  const { t } = useTranslation(["policy", "files", "remove"]);
  const policyName = usePolicyName(e.repo);
  const { repo, target, detail, draft, overview, row } = e;
  const own = detail?.rules.own ?? [];
  const prices = usePrices(e);
  const rows = useRows(e, prices.known);
  const [asText, setAsText] = useState<string | null>(null);
  const isTyping = asText === `${repo}|${target}`;
  const kept = rows.filter((r) => r.state !== "removed" && r.price && !r.price.error);
  const keptOut = kept.length > 0 && t("rules.keepingOut", { files: t("files:count", { count: kept.reduce((n, r) => n + (r.price?.files ?? 0), 0), shown: format.count(kept.reduce((n, r) => n + (r.price?.files ?? 0), 0)) }), size: format.size(kept.reduce((n, r) => n + (r.price?.bytes ?? 0), 0)) });
  /** What a rule keeps out, and how many folders, which only show where there is room. */
  const priceOf = ({ price }: Row): readonly [text: string, folders?: string] => {
    if (!price) return [t("rules.notSized")];
    if (price.error) return [t("rules.error", { reason: price.error })];
    const text = `${t("files:count", { count: price.files, shown: format.count(price.files) })} · ${format.size(price.bytes)}`;
    return price.dirs ? [text, ` · ${t("remove:folders", { count: price.dirs, shown: format.count(price.dirs) })}`] : [text];
  };
  const origin = detail?.rules.inherited_active ? detail.rules.inherited_origin ?? "" : "";
  const above = detail?.rules.inherited ?? [];
  const globalRules = overview?.global.rule_count ?? 0;
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2 text-(length:--fs-xs)">
        <span className="text-muted" data-field="own-rules">{t("rules.own", { count: rows.length })}</span>{keptOut && <span className="text-ok">{keptOut}</span>}<span className="flex-1" />
        {prices.error && <span className="text-danger">{prices.error}</span>}
        <span className="text-muted">{prices.at ? t("rules.sizesFrom", { when: format.ago(prices.at) }) : target === GLOBAL && t("rules.sizesLater")}</span>
        {prices.isMissing && own.length > 0 && <Button className={SMALL} disabled={prices.isWorking} onClick={prices.again}>{t("rules.workOut")}</Button>}
        {detail && !isTyping && <Button look="quiet" className="h-6" icon={PencilSimple} title={t("rules.asTextTip")} data-testid="rules-as-text" onClick={() => setAsText(`${repo}|${target}`)}>{t("rules.asText")}</Button>}
      </div>
      {detail && <Note>{target === GLOBAL ? t("rules.globalNote") : t("rules.anchoredNote", { folder: folderOf(target) })}</Note>}
      {row?.global_shadowed && globalRules > 0 && <Callout>{t("rules.replaces", { count: rows.length, all: t("rules.count", { count: globalRules }) })}</Callout>}
      {isTyping ? <AsText key={asText} e={e} onDone={() => setAsText(null)} /> : (
        <>
          {draft.order && (
            <div className="flex items-center gap-2" data-testid="order-changed"><Pill tone="warn">{t("rules.newOrder")}</Pill><Note className="flex-1">{t("rules.orderNote")}</Note><Button look="quiet" className={SMALL} onClick={() => changeDraft(repo, target, () => ({ order: null, removedAt: {} }))}>{t("rules.undoOrder")}</Button></div>
          )}
          {rows.length > 0 && (
            <List className="max-h-[max(12rem,calc(100vh-26rem))]" data-testid="rules">
              {rows.map((r) => { const [price, folders] = priceOf(r); return (
                <ListRow key={`${r.state}|${r.nth}|${r.rule}`} className="phone:flex-wrap" data-testid="rule">
                  <span translate="no" className={cn("min-w-20 flex-1 font-mono break-all phone:basis-full", r.state === "removed" && "line-through opacity-50")}>{r.rule}</span>
                  <span title={folders && price + folders} className={cn("text-right text-(length:--fs-xs) text-muted tabular-nums", r.price?.error ? "text-danger" : "shrink-0 whitespace-nowrap")}>{price}{folders && <span className="@max-lg:hidden phone:inline">{folders}</span>}</span>{r.state === "added" && <Pill tone="warn">{t("notSaved")}</Pill>}
                  <Button look="quiet" className={SMALL} onClick={() => showMatches({ repo, target, pattern: r.rule, mode: r.state === "added" ? "index" : "disk", rules: own })}>{t("rules.preview")}</Button>
                  {r.state === "own" ? <Button look="quiet" className={SMALL} onClick={() => removeRule(repo, target, r.rule)}>{t("remove")}</Button>
                    : <Button look="quiet" className={SMALL} onClick={() => (r.state === "added" ? undoAdd(repo, target, r.rule) : undoRemove(repo, target, r.rule, own))}>{t("undo")}</Button>}
                </ListRow>
              ); })}
            </List>
          )}
          {detail && !rows.length && <Note>{t("rules.none")}</Note>}
          <AddRule key={target} e={e} own={own} />
        </>
      )}
      {above.length > 0 && (
        <div>
          <p className="mb-1 text-xs font-medium">{t("inherited.title")} <span className="font-normal text-muted">{t("inherited.count", { count: above.length, from: policyName(origin || GLOBAL) })}</span></p>
          <List className="max-h-55">{above.map((rule) => <ListRow key={rule}><span translate="no" className="font-mono break-all opacity-70">{rule}</span></ListRow>)}</List>
          {origin && <Note className="mt-1">{t("inherited.note")} <button type="button" className="text-link underline" onClick={() => e.go(origin)}>{t("inherited.go")}</button></Note>}
        </div>
      )}
      <IgnoreFiles e={e} />
    </div>
  );
}
