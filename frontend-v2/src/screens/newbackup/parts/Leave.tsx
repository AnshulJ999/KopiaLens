import { CaretDown, CircleNotch, X } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { usePolicyName } from "@/panels/exclude/names";
import { showPolicy } from "@/panels/policy/PolicyPanel";
import { openSettings } from "@/panels/settings/openSettings";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Fold } from "@/ui/Fold";
import { Input, Note } from "@/ui/parts";
import { choose, useChoices } from "../choices";
import { lookAgain, useSystem } from "../facts";
import { isReady, READY, ruleOf, rulesOf } from "../lists";
import { type ListFigure, ruleFrom } from "../plan";
import type { Plan } from "../usePlan";

const LINK = "tap underline underline-offset-2 hover:text-fg";

/** The rules of a list, and the biggest of what they name. */
function Finds({ list }: { list: ListFigure }) {
  const { t } = useTranslation("newbackup");
  const system = useSystem();
  const more = list.count - list.examples.length;
  return (
    <div className="space-y-1.5 px-3 pb-2.5 pl-9 text-xs">
      <p className="flex flex-wrap gap-1"><span className="text-muted">{t("leave.rules")}</span>{rulesOf(list.id, system).map((r) => <code key={r} translate="no" className="rounded bg-surface2 px-1 break-all">{r}</code>)}</p>
      {list.examples.length > 0 && (
        <ul>
          {list.examples.map((e) => <li key={e.path} className="flex gap-3"><span translate="no" className="min-w-0 flex-1 break-all text-muted">{e.path}</span>{e.size !== null && <span className="shrink-0 tabular-nums">{format.size(e.size)}</span>}</li>)}
          {more > 0 && <li className="text-muted">{t("leave.more", { count: more })}</li>}
        </ul>
      )}
    </div>
  );
}

function ListLine({ list, tile, onDrop }: { list: ListFigure; tile: boolean; onDrop?: (() => void) | undefined }) {
  const { t } = useTranslation("newbackup");
  const [open, setOpen] = useState(false);
  const own = ruleOf(list.id);
  const ready = isReady(list.id) ? list.id : null;
  const mayMatter = ready !== null && !READY[ready].on;
  const name: ReactNode = own === null ? ready && t(`leave.list.${ready}.name`) : <code translate="no">{own}</code>;
  const about = own === null ? ready && t(`leave.list.${ready}.about`) : list.unread ? <span className="text-danger">{t("leave.unread")}</span> : list.count === 0 ? t("leave.nothingYet") : t("leave.own");
  return (
    <li data-testid={`leave-${ready ?? "own"}`} className={cn(tile ? "rounded-md border border-bd" : "border-b border-bd-soft last:border-b-0", tile && list.on && "border-fg bg-sel")}>
      <div className="flex items-center gap-2.5 px-3 py-1.5 text-sm">
        <label className="flex min-w-0 flex-1 items-center gap-2.5 touch:min-h-11">
          <input type="checkbox" autoComplete="off" checked={list.on} onChange={(e) => choose({ lists: { ...useChoices.getState().lists, [list.id]: e.target.checked } })} />
          <span className="min-w-0 flex-1"><span className="font-medium">{name}</span>{mayMatter && <span className="mx-1.5"><span className="kl-pill kl-warn">{t("leave.yourCall")}</span></span>}{" "}<span className={cn("text-xs text-muted", tile && "block")}>{about}</span></span>
        </label>
        {list.bytes !== null && <span className={cn("w-20 shrink-0 text-right whitespace-nowrap tabular-nums", list.on ? "font-medium text-ok" : "text-muted")}>{format.size(list.bytes)}</span>}
        {onDrop && <IconButton icon={X} size={14} label={t("leave.drop")} onClick={onDrop} />}
        <IconButton icon={CaretDown} size={13} label={t("leave.details")} aria-expanded={open} onClick={() => setOpen(!open)} className={cn("transition-transform", open && "rotate-180")} />
      </div>
      <Fold open={open}><Finds list={list} /></Fold>
    </li>
  );
}

/** What stays out of the backup: what its rules leave out already, ready-made lists with what each finds, and rules of the user's own. */
export function Leave({ repo, folders, figures, choices, isFirst }: Plan) {
  const { t } = useTranslation("newbackup");
  const policyName = usePolicyName(repo);
  const tiles = useDesign<"rows" | "tiles">("nblists", "rows") === "tiles";
  const system = useSystem();
  const [typed, setTyped] = useState("");
  const [isWrong, setIsWrong] = useState(false);
  const { lists, already, isMeasuring, isSized, canLook, unseen } = figures;
  const from = [...new Set(folders.map((f) => f.rulesFrom))];
  const [only] = from;
  const add = () => {
    const text = typed.trim();
    const rule = text && ruleFrom(text, choices.folders, system);
    if (rule === null) return setIsWrong(true);
    if (rule && !choices.rules.includes(rule)) choose({ rules: [...choices.rules, rule] });
    setTyped("");
  };
  if (!folders.length) return <Note>{t("leave.pickFirst")}</Note>;
  return (
    <div className="space-y-2.5">
      {lists.length > 0 && <Note>{t(canLook ? "leave.lead" : "leave.leadUnseen")}</Note>}
      {!isFirst && already > 0 && (
        <p data-testid="left-already" className="flex items-center gap-2.5 rounded-md bg-surface2 px-3 py-1.5 text-xs">
          <span className="min-w-0 flex-1">{from.length === 1 && only ? <>{t("leave.already", { policy: policyName(only) })} <button type="button" className={cn(LINK, "text-muted")} onClick={() => showPolicy(repo, only)}>{t("leave.seeRules")}</button></> : t("leave.alreadyMany")}</span>
          <span className="shrink-0 text-sm tabular-nums">{format.size(already)}</span>
        </p>
      )}
      {lists.length > 0
        ? <ul className={cn(tiles ? "grid gap-2 @xl:grid-cols-2" : "rounded-md border border-bd", isMeasuring && "kl-waiting")}>
          {lists.map((l) => <ListLine key={l.id} list={l} tile={tiles} onDrop={ruleOf(l.id) === null ? undefined : () => choose({ rules: choices.rules.filter((r) => r !== ruleOf(l.id)) })} />)}
        </ul>
        : !isMeasuring && canLook && folders.some((f) => f.measure) && <Note>{t("leave.nothing")}</Note>}
      {isMeasuring && <Note className="flex items-center gap-2" data-testid="measuring"><CircleNotch size={14} className="animate-spin" />{t("leave.looking")}</Note>}
      {!isMeasuring && unseen.length > 0 && <Note role="alert" data-testid="unseen" className="text-warn">{t("leave.unseen", { folders: unseen.join(", ") })} <button type="button" className={LINK} onClick={() => void lookAgain()}>{t("leave.again")}</button></Note>}
      {!isMeasuring && !isSized && !unseen.length && <Note>{t("leave.noSizes")} <button type="button" className={LINK} onClick={() => openSettings("diskscan")}>{t("leave.turnOn")}</button></Note>}
      <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); add(); }}>
        <Input value={typed} onChange={(e) => { setTyped(e.target.value); setIsWrong(false); }} aria-invalid={isWrong || undefined} aria-label={t("leave.ownLabel")} placeholder={t("leave.ownHint")} data-testid="own-rule" spellCheck={false} className="h-8 max-w-sm font-mono" />
        <Button type="submit" disabled={!typed.trim()} className="h-8 phone:h-10">{t("leave.add")}</Button>
      </form>
      {isWrong && <Note role="alert" className="text-danger">{t("leave.wrong")}</Note>}
    </div>
  );
}
