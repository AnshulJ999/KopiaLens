import { useState } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { queryClient } from "@/data/client";
import { clientQuery, ownerOf } from "@/data/owners";
import { GLOBAL, overviewQuery } from "@/data/policies";
import { appQuery } from "@/data/app";
import { useTabQuery } from "@/data/tabQuery";
import { Button } from "@/ui/Button";
import { notifyFailure, notifyInfo } from "@/ui/notice";
import { closePanels, showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { addCreated, countAll, draftsNow, useDrafts } from "./drafts";
import { Editor, LayoutSwitch } from "./Editor";
import { showReview } from "./Review";
import { nearest } from "./targets";
import { mayLeave, useDiscardAll } from "./Unsaved";
import { useEditing } from "./useEditing";

/** "Review 3 changes in 2 policies…", and the way to drop them; nothing while there are none. */
export function DraftButtons({ repo, onSaved }: { repo: string; onSaved?: () => void }) {
  const { t } = useTranslation("policy");
  const drafts = useDrafts(repo);
  const discard = useDiscardAll(repo);
  const count = countAll(drafts);
  const policies = Object.keys(drafts).length;
  if (!count) return null;
  return (
    <>
      <Button data-testid="policy-discard" onClick={() => void discard()}>{t("discard")}</Button>
      <Button look="primary" data-testid="policy-review" onClick={() => showReview(repo, undefined, onSaved)}>{policies > 1 ? t("reviewIn", { changes: t("changes", { count }), count: policies }) : t("reviewAll", { count })}</Button>
    </>
  );
}

function Tools({ repo, target }: { repo: string; target: string }) {
  const { t } = useTranslation("policy");
  // The tab has the same unsaved changes, so there is nothing to ask.
  const toTab = () => { closePanels(); openTab(repo, "policies", { policy: target }); };
  return <><Button look="quiet" className="phone:hidden" title={t("openInTabTip")} onClick={toTab}>{t("openInTab")}</Button><LayoutSwitch /></>;
}

function PolicyPanel({ repo, first, onClose }: { repo: string; first: string; onClose: () => void }) {
  const { t } = useTranslation("policy");
  const { data: repoName } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo)?.name });
  const hasChanges = countAll(useDrafts(repo)) > 0;
  const [target, setTarget] = useState(first);
  const go = (next: string) => void mayLeave(repo, target).then((may) => { if (may) setTarget(next); });
  const e = useEditing(repo, target, go);
  const closed = () => {
    onClose();
    const count = countAll(draftsNow(repo));
    if (count) notifyInfo(t("keptForLater", { count }), { label: t("openPolicies"), run: () => { closePanels(); openTab(repo, "policies", { policy: target }); } });
  };
  return (
    <Panel id="policy" size="wide" tall title={t("one")} help={t("oneHelp")} docs="policies" subtitle={repoName} tools={<Tools repo={repo} target={target} />} place={target} onClose={closed} mayClose={() => mayLeave(repo, target, onClose)}
      // Once its changes are saved it closes by itself: the job shows how that goes.
      {...(hasChanges && { footer: { end: <DraftButtons repo={repo} onSaved={onClose} /> } })}>
      <div className="min-h-full bg-canvas p-3"><Editor e={e} /></div>
    </Panel>
  );
}



/** One policy in a panel over the open tab. `create`: a folder that has none yet gets one to write. */
export function showPolicy(repo: string, target: string, { create = false }: { create?: boolean } = {}): void {
  if (create) addCreated(repo, target);
  showPanel((close) => <PolicyPanel repo={repo} first={target} onClose={close} />);
}

/** The policy that rules a path, in a panel. Without a source it is this computer's path. */
export async function showPolicyFor(repo: string, source: string | null, path: string): Promise<void> {
  try {
    const overview = await queryClient.ensureQueryData(overviewQuery(repo));
    const owner = source ? ownerOf(source) : await queryClient.ensureQueryData(clientQuery(repo));
    showPolicy(repo, nearest(overview, Object.keys(draftsNow(repo)).filter((x) => x !== GLOBAL && x.includes(":")), owner, path));
  } catch (error) {
    notifyFailure(error);
  }
}
