import { useQueries } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { changesQuery, type PolicyDiff, type RulePrice } from "@/data/policies";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { usePolicyName } from "@/panels/exclude/names";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note } from "@/ui/parts";
import { changesOf, countOf, draftsNow, dropDrafts } from "./drafts";
import { FieldChanges } from "./FieldRows";
import { RuleDiff } from "./RuleDiff";
import { isRetention } from "@/data/retention";
import { Effect } from "./Effect";

/** What adding or removing a rule does to the files, where that is known. */
function Impact({ rule, price, added }: { rule: string; price: RulePrice | null | undefined; added: boolean }) {
  const { t } = useTranslation(["files", "remove", "policy"]);
  if (!price) return null;
  const words = price.error ? t("policy:rules.error", { reason: price.error })
    : [t("count", { count: price.files, shown: format.count(price.files) }), format.size(price.bytes), price.dirs ? t("remove:folders", { count: price.dirs, shown: format.count(price.dirs) }) : ""].filter(Boolean).join(" · ");
  return <p className="flex items-center gap-2 text-(length:--fs-xs)"><span translate="no" className={`min-w-0 flex-1 font-mono break-all ${added ? "text-ok" : "text-danger"}`}>{added ? "+" : "−"} {rule}</span><span className="shrink-0 text-muted tabular-nums">{words}</span></p>;
}

function Changed({ repo, removing, diff }: { repo: string; removing: boolean; diff: PolicyDiff }) {
  const { t } = useTranslation("policy");
  const policyName = usePolicyName(repo);
  const { errors, field_changes: fields, added, removed, order_changed: moved } = diff;
  const rules = added.length > 0 || removed.length > 0 || moved;
  return (
    <div className="space-y-1.5">
      {errors.map((error) => <Callout key={error} danger>{t("review.refused", { reason: error })}</Callout>)}
      {diff.will_create_policy && <Callout>{t("review.creates")}</Callout>}
      {moved && <Note>{t("review.moved")}</Note>}
      {removing && <Note>{t("review.removes")}</Note>}
      {fields.length > 0 && <FieldChanges repo={repo} changes={fields} />}

      {rules && <RuleDiff label={policyName(diff.target)} before={diff.current_rules} after={diff.resulting_rules} />}
      {added.map((rule, i) => <Impact key={rule} rule={rule} price={diff.impact.added[i]} added />)}
      {removed.map((rule, i) => <Impact key={rule} rule={rule} price={diff.impact.removed[i]} added={false} />)}
      {!rules && !fields.length && !removing && <Note>{t("review.same")}</Note>}
    </div>
  );
}

function Save({ repo, writes, ready, onSaved }: { repo: string; writes: readonly ({ target: string } & ReturnType<typeof changesOf>)[]; ready: boolean; onSaved: (() => void) | undefined }) {
  const { t } = useTranslation(["policy", "common"]);
  const policyName = usePolicyName(repo);
  const close = useClosePanel();
  const off = useWhyOff(repo, "non_destructive");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    const changes = writes.reduce((sum, w) => sum + countOf(w), 0);
    const yes = await ask({
      title: t("save.ask"), facts: [[t("save.changes"), t("save.across", { changes, count: writes.length })], [t("save.policies"), writes.map((w) => policyName(w.target)).join(", ")]], note: t("save.note"), confirm: t("save.button"),
    });
    if (!yes) return;
    setBusy(true);
    const id = await startJob("policy_write", repo, { writes }, t("policies", { count: writes.length }));
    setBusy(false);
    if (!id) return;
    dropDrafts(repo, writes.map((w) => w.target));
    close();
    onSaved?.();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="primary" data-testid="policy-save" disabled={!ready || busy || off !== null} onClick={() => void save()}>{t("save.button")}</Button>
    </>
  );
}

function Review({ repo, targets, onSaved, onClose }: { repo: string; targets: readonly string[]; onSaved: (() => void) | undefined; onClose: () => void }) {
  const { t } = useTranslation(["policy", "common"]);
  const policyName = usePolicyName(repo);
  // As they were when the review opened: that is what gets looked at and saved.
  const [writes] = useState(() => targets.flatMap((target) => { const draft = draftsNow(repo)[target]; return draft ? [{ target, ...changesOf(draft) }] : []; }));
  const answers = useQueries({ queries: writes.map(({ target, ...changes }) => changesQuery(repo, target, changes)) });
  const ready = writes.length > 0 && answers.every((a) => a.data && !a.data.errors.length);
  const kept = writes.flatMap(({ target, fields }) => { const some = Object.entries(fields).filter(([path]) => isRetention(path)); return some.length ? [{ target, fields: Object.fromEntries(some) }] : []; });
  return (
    <Panel id="policy-review" size="large" title={t("review.title")} onClose={onClose} footer={{ start: <Note className="phone:hidden">{t("review.backup")}</Note>, end: <Save repo={repo} writes={writes} ready={ready} onSaved={onSaved} /> }}>
      <div className="space-y-3 p-4">
        <Note>{t("review.note")}</Note>
        {writes.map(({ target, delete_policy }, i) => {
          const { data, error } = answers[i] ?? {};
          return (
            <section key={target} className="rounded-md border border-bd bg-surface2 p-3" data-testid="policy-changes">
              <div className="mb-1.5 flex items-center gap-2"><h3 translate="no" className="min-w-0 flex-1 text-xs font-medium break-all">{target === "global" ? t("globalPolicy") : policyName(target)}</h3>{data?.command && <Button look="quiet" className="h-5.5" onClick={() => copyText(data.command)}>{t("common:copyCommand")}</Button>}</div>
              {error ? <Callout role="alert">{error.message}</Callout> : data ? <Changed repo={repo} removing={delete_policy} diff={data} /> : <Note aria-live="polite">{t("review.working")}</Note>}
            </section>
          );
        })}
        {kept.length > 0 && <section className="space-y-1.5 rounded-md border border-bd bg-surface2 p-3"><h3 className="text-xs font-medium">{t("impact.title")}</h3><Effect repo={repo} writes={kept} /><Note>{t("impact.note")}</Note></section>}
      </div>
    </Panel>
  );
}

/** Shows what unsaved changes come to, and saves them. */
export const showReview = (repo: string, targets: readonly string[] = Object.keys(draftsNow(repo)), onSaved?: () => void): void =>
  showPanel((close) => <Review repo={repo} targets={targets} onSaved={onSaved} onClose={close} />);
