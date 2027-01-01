import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { queryClient } from "@/data/client";
import { fieldsQuery } from "@/data/policies";
import { useTabQuery } from "@/data/tabQuery";
import { usePolicyName } from "@/panels/exclude/names";
import { savePrefs } from "@/state/prefs";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { List, ListRow } from "@/ui/panel/parts";
import { Check } from "@/ui/parts";
import { countAll, type Draft, draftNow, draftsNow, dropDrafts } from "./drafts";
import { showReview } from "./Review";
import { useShown } from "./values";

/** A draft in words, one change per line. */
export function useChangeLines(repo: string): (draft: Draft) => string[] {
  const { t } = useTranslation("policy");
  const { data: fields = [] } = useTabQuery({ ...fieldsQuery(repo), select: (m) => m.fields });
  const { shown } = useShown();
  return (draft) => [
    ...Object.entries(draft.fields).map(([path, value]) => { const field = fields.find((f) => f.path === path); return `${field?.label ?? path}: ${value === null || !field ? t("inherit") : shown(field, value)}`; }),
    ...draft.add.map((rule) => t("line.add", { rule })), ...draft.remove.map((rule) => t("line.remove", { rule })), ...(draft.order ? [t("line.order")] : []), ...(draft.delete_policy ? [t("line.policy")] : []),
  ];
}

type Choice = "stay" | "discard" | "keep" | "save";

function Buttons({ count, onChoose }: { count: number; onChoose: (choice: Choice) => void }) {
  const { t } = useTranslation("policy");
  const close = useClosePanel();
  const choose = (choice: Choice) => () => { onChoose(choice); close(); };
  return (
    <>
      <Button onClick={choose("stay")}>{t("unsaved.stay")}</Button>
      <Button look="danger" data-testid="unsaved-discard" onClick={choose("discard")}>{t("unsaved.discard", { count })}</Button>
      <Button data-testid="unsaved-keep" title={t("unsaved.keepTip")} onClick={choose("keep")}>{t("unsaved.keep")}</Button>
      <Button look="primary" data-testid="unsaved-save" onClick={choose("save")}>{t("unsaved.save")}</Button>
    </>
  );
}

function Unsaved({ repo, target, onDone }: { repo: string; target: string; onDone: (choice: Choice, always: boolean) => void }) {
  const { t } = useTranslation("policy");
  const policyName = usePolicyName(repo);
  const [lines] = useState(useChangeLines(repo)(draftNow(repo, target)));
  const [choice, setChoice] = useState<Choice>("stay");
  const [always, setAlways] = useState(false);
  return (
    <Panel id="policy-unsaved" size="medium" title={<span className="break-words">{t("unsaved.title", { policy: policyName(target) })}</span>} onClose={() => onDone(choice, always)} footer={{ end: <Buttons count={lines.length} onChoose={setChoice} /> }}>
      <div className="space-y-3 p-4">
        <List className="max-h-55">{lines.map((line) => <ListRow key={line}><span className="break-all">{line}</span></ListRow>)}</List>
        <Check checked={always} onChange={(e) => setAlways(e.target.checked)} className="text-muted">{t("unsaved.always")}</Check>
      </div>
    </Panel>
  );
}

/** Asks what to do with a policy's unsaved changes before it is left. True when it may be. */
export async function mayLeave(repo: string, target: string, onSaved?: () => void): Promise<boolean> {
  if (!draftsNow(repo)[target] || queryClient.getQueryData(appQuery.queryKey)?.settings.kopialens?.policy_leave === "keep") return true;
  await queryClient.ensureQueryData(fieldsQuery(repo)).catch(() => undefined); // the names of its settings
  const [choice, always] = await new Promise<[Choice, boolean]>((resolve) => showPanel((close) => <Unsaved repo={repo} target={target} onDone={(...done) => { close(); resolve(done); }} />));
  if (always && choice !== "stay") savePrefs({ policy_leave: "keep" }).catch(notifyFailure);
  if (choice === "discard") dropDrafts(repo, [target]);
  if (choice === "save") showReview(repo, [target], onSaved);
  return choice === "discard" || choice === "keep";
}

/** Drops every unsaved change of a repository, once the user has seen which they are. */
export function useDiscardAll(repo: string): () => Promise<void> {
  const { t } = useTranslation("policy");
  const linesOf = useChangeLines(repo);
  const policyName = usePolicyName(repo);
  return async () => {
    const drafts = Object.entries(draftsNow(repo));
    const count = countAll(draftsNow(repo));
    const facts = drafts.slice(0, 6).map(([target, draft]) => { const lines = linesOf(draft); return [policyName(target), lines.slice(0, 4).join("; ") + (lines.length > 4 ? "; …" : "")] as const; });
    if (await ask({ title: t("unsaved.ask", { count }), facts, confirm: t("unsaved.discard", { count }), danger: true })) dropDrafts(repo);
  };
}
