import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { folderOf, useSourceName } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import { GLOBAL, targetOf } from "@/data/policies";
import { COUNTS, type Count, type Counts, effectQuery, fieldsOf, originsOf, type RetentionEffect, type RetentionWrite, setTried } from "@/data/retention";
import * as format from "@/format/format";
import { usePolicyName } from "@/panels/exclude/names";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { Options } from "@/ui/Options";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards, List, ListRow, Section } from "@/ui/panel/parts";
import { Callout, Note, Segments } from "@/ui/parts";
import { deletedIn, GoneList } from "./Effect";

export interface Applied {
  repo: string;
  source: string;
  inForce: Counts;
  from: Readonly<Record<Count, string>>;
  /** All six, as they were simulated. */
  counts: Counts;
}

/** The folder's own policy gets all six, so that it keeps what was simulated whatever a policy above it says later. */
const ownWrite = ({ source, counts }: Applied): RetentionWrite[] => [{ target: source, fields: fieldsOf(counts) }];
/** The others only what was changed, each where the count comes from today. */
function aboveWrites({ inForce, from, counts }: Applied): RetentionWrite[] {
  const changed = COUNTS.filter((c) => counts[c] !== inForce[c]);
  return originsOf(from, changed).map((target) => ({ target, fields: fieldsOf(Object.fromEntries(changed.filter((c) => targetOf(from[c]) === target).map((c) => [c, counts[c]]))) }));
}

function Buttons({ of, writes, ids, isWhole, name }: { of: Applied; writes: readonly RetentionWrite[]; ids: readonly string[] | null; isWhole: boolean; name: string }) {
  const { t } = useTranslation(["policy", "common", "remove"]);
  const close = useClosePanel();
  const [offSave, offDelete] = [useWhyOff(of.repo, "non_destructive"), useWhyOff(of.repo, "full")];
  const [busy, setBusy] = useState(false);
  const count = ids?.length ?? 0;
  const save = async (deletes: boolean) => {
    if (!ids) return;
    const goes = t("remove:snapshots", { count });
    const yes = await ask({
      title: t(deletes ? "apply.askDelete" : "apply.ask", { count }), facts: [[t("apply.policy"), name], [t("apply.goes"), goes]], confirm: deletes ? t("apply.deleteNow", { count }) : t("apply.save"),
      ...(deletes ? { danger: true, callout: t("apply.noWayBack"), note: t("remove:spaceLater") } : { note: count ? t("apply.later") : t("apply.backup") }),
    });
    if (!yes) return;
    setBusy(true);
    const then = deletes ? { then: { kind: "snapshot_delete", params: { snapshot_ids: [...ids] } } } : {};
    const id = await startJob("policy_write", of.repo, { writes, ...then }, deletes ? t("apply.jobDelete", { name, count }) : t("apply.job", { name }));
    setBusy(false);
    if (!id) return;
    setTried(of.repo, of.source, {});
    close();
  };
  const wait = !ids || busy;
  return (
    <>
      <Button onClick={close}>{t("common:cancel")}</Button>
      {count > 0 && isWhole && <Button look="danger-line" data-testid="apply-delete" disabled={wait || offSave !== null || offDelete !== null} title={offDelete ?? t("apply.deleteTip")} onClick={() => void save(true)}>{t("apply.saveAndDelete")}…</Button>}
      <Button look="primary" data-testid="apply-save" disabled={wait || offSave !== null} onClick={() => void save(false)}>{t("apply.save")}…</Button>
    </>
  );
}

/** What each folder loses: the one that was simulated first, then those that free the most. */
function ByFolder({ rows, first, nameOf }: { rows: RetentionEffect["rows"]; first: string; nameOf: (source: string) => string }) {
  const { t } = useTranslation("policy");
  const sorted = rows.toSorted((a, b) => Number(b.source === first) - Number(a.source === first) || b.reclaim - a.reclaim);
  return (
    <List className="max-h-64" data-testid="gone-by-folder">
      {sorted.map((r) => (
        <ListRow key={r.source}>
          <span translate="no" title={nameOf(r.source)} className={cn("min-w-0 flex-1 truncate", r.source === first && "font-semibold")}>{nameOf(r.source)}</span>
          <span className="w-24 shrink-0 text-right text-muted tabular-nums phone:hidden">{format.count(r.kept_before)} → {format.count(r.kept_after)}</span>
          <span className="w-18 shrink-0 text-right tabular-nums">{t("apply.go", { shown: format.count(r.delete) })}</span>
          <span className="w-20 shrink-0 text-right text-muted tabular-nums">{format.size(r.reclaim)}</span>
        </ListRow>
      ))}
    </List>
  );
}

function Apply({ of, onClose }: { of: Applied; onClose: () => void }) {
  const { t } = useTranslation(["policy", "simulate", "remove"]);
  const { repo, source, inForce, from, counts } = of;
  const policyName = usePolicyName(repo);
  const sourceName = useSourceName(repo);
  const offSave = useWhyOff(repo, "non_destructive");
  const [where, setWhere] = useState<"own" | "above">("own");
  const [own, above] = [ownWrite(of), aboveWrites(of)];
  // Where all of it is the folder's own already, there is nothing to choose.
  const hasChoice = above.some((w) => w.target !== source);
  const writes = where === "own" ? own : above;
  const { data, error, isPlaceholderData } = useQuery(effectQuery(repo, writes, true));
  const { data: wide } = useQuery({ ...effectQuery(repo, above), enabled: hasChoice });
  const effect = data && !isPlaceholderData ? data : undefined;
  const nameOf = (target: string) => (target === GLOBAL ? t("policy:globalPolicy") : policyName(target));
  const name = writes.map((w) => nameOf(w.target)).join(", ");
  const count = effect ? deletedIn(effect.rows) : 0;
  const others = effect?.rows.filter((r) => r.source !== source) ?? [];
  const changed = COUNTS.filter((c) => counts[c] !== inForce[c]);
  const [listed, setListed] = useState<"folders" | "each">("folders");
  const losing = effect?.rows.filter((r) => r.delete > 0) ?? [];
  const by = losing.length > 1 ? listed : "each";
  return (
    <Panel id="apply-retention" size="large" title={t("policy:apply.title")} subtitle={<span translate="no">{sourceName(source)}</span>} docs="simulate" onClose={onClose}
      footer={{ start: <Note className="phone:hidden">{t("policy:apply.backup")}</Note>, end: <Buttons of={of} writes={writes} ids={effect?.snapshots?.map((s) => s.id) ?? null} isWhole={effect?.is_whole ?? false} name={name} /> }}>
      <div className="space-y-4 p-4">
        {offSave && <Callout>{offSave}</Callout>}
        {hasChoice && (
          <Section title={t("policy:apply.where")}>
            <Options label={t("policy:apply.where")} columns="two" value={where} onChoose={setWhere} choices={[
              { id: "own", name: t("policy:apply.own"), about: t("policy:apply.ownAbout", { folder: folderOf(source) }) },
              { id: "above", name: above.map((w) => nameOf(w.target)).join(", "), about: wide ? t("policy:apply.aboveAbout", { count: wide.rows.length }) : t("policy:effect.working") },
            ]} />
          </Section>
        )}
        <Section title={t("policy:apply.changes")}>
          <ul className="flex flex-wrap gap-x-6 gap-y-1 text-xs">
            {changed.map((c) => <li key={c} title={t("simulate:from") + " " + nameOf(targetOf(from[c]))} className="tabular-nums"><span className="text-muted">{t(`simulate:rules.${c}`)}</span> {inForce[c]} → <b className="font-medium">{counts[c]}</b></li>)}
          </ul>
          {where === "own" && <Note>{t("policy:apply.ownKeeps", { all: COUNTS.map((c) => counts[c]).join(" / ") })}</Note>}
        </Section>
        {error && <Callout role="alert" danger>{error.message}</Callout>}
        {!effect && !error && <Note aria-live="polite">{t("policy:effect.working")}</Note>}
        {effect && (
          <>
            <Cards>
              <Card field="snapshots" look={count ? "warn" : "plain"} name={t("policy:apply.goes")} value={format.count(count)} />
              <Card field="reclaimable" look="ok" name={t("remove:reclaimable")} tip={t("remove:reclaimableTip")} value={format.size(effect.combined_reclaim)} />
              <Card field="folders" name={t("policy:apply.folders")} value={format.count(effect.rows.length)} />
              <Card field="pinned" name={t("policy:apply.pinned")} tip={t("policy:apply.pinnedTip")} value={format.count(effect.rows.reduce((sum, r) => sum + r.pins, 0))} />
            </Cards>
            {others.length > 0 && <Callout data-testid="apply-others">{t("policy:apply.others", { count: others.length, names: others.slice(0, 4).map((r) => sourceName(r.source)).join(", ") + (others.length > 4 ? ", …" : "") })}</Callout>}
            {count > 0
              ? (
                <Section title={t("policy:apply.list")} count={by === "folders" ? t("policy:apply.inFolders", { shown: format.count(count), count: losing.length }) : t("remove:newestFirst", { shown: format.count(count) })}
                  actions={losing.length > 1 && <Segments label={t("policy:apply.by")} data-testid="apply-by" value={by} onChoose={setListed} choices={[{ id: "folders", label: t("policy:apply.folders_by") }, { id: "each", label: t("policy:apply.each_by") }]} />}>
                  {by === "folders" ? <ByFolder rows={losing} first={source} nameOf={sourceName} /> : <GoneList repo={repo} effect={effect} />}
                  <Note>{by === "folders" && `${t("policy:apply.alone")} `}{t("policy:apply.later")}</Note>
                </Section>
              )
              : <Note>{t("policy:effect.none")}</Note>}
          </>
        )}
      </div>
    </Panel>
  );
}

/** Takes a simulated retention over: shows where it goes and which snapshots that costs, and saves it. */
export const showApplyRetention = (of: Applied): void => showPanel((close) => <Apply of={of} onClose={close} />);
