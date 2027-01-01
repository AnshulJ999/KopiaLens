import { ArrowClockwise, ArrowLeft } from "@phosphor-icons/react";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { repoKey } from "@/data/areas";
import { GLOBAL, overviewQuery } from "@/data/policies";
import { useTabQuery } from "@/data/tabQuery";
import { useIsPhone } from "@/look/layout";
import { showPolicyBackups } from "@/panels/policy/Backups";
import { countAll, useCreated, useDrafts } from "@/panels/policy/drafts";
import { Editor, LayoutSwitch } from "@/panels/policy/Editor";
import { showNewPolicy } from "@/panels/policy/NewPolicy";
import { DraftButtons } from "@/panels/policy/PolicyPanel";
import { mayLeave } from "@/panels/policy/Unsaved";
import { useEditing } from "@/panels/policy/useEditing";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { notifyWarning } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Input } from "@/ui/parts";
import { Settling } from "@/ui/Settling";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { PolicyList, useListWidth } from "./PolicyList";
import { Several } from "./Several";
import { forgetSeveral, useSeveralStart } from "./severalStart";

/** What the tab's address can say. */
const POLICIES = { policy: "" };

function One({ repo, target, onGo }: { repo: string; target: string; onGo: (target: string) => void }) {
  return <Editor e={useEditing(repo, target, onGo)} />;
}

/** kopia's rules for each folder: what is left out, how long it is kept, when it runs and more. */
export function Policies({ repo }: { repo: string }) {
  const { t } = useTranslation("policy");
  const phone = useIsPhone();
  const [{ policy }, change] = useView(repo, "policies", POLICIES);
  const { data: overview, error, isFetching, refetch } = useTabQuery(overviewQuery(repo));
  const client = useQueryClient();
  // The open policy with what is in effect and its sizes, not only the list beside it.
  const refresh = () => void client.invalidateQueries({ queryKey: repoKey("policies", repo) });
  const drafts = useDrafts(repo);
  const created = useCreated(repo);
  const [filter, setFilter] = useState("");
  const start = useSeveralStart((all) => all[repo]);
  const [chosen, setChosen] = useState<readonly string[] | null>(null);
  // What was picked by hand belongs to the start before
  const [known, setKnown] = useState(start?.number);
  if (start?.number !== known) {
    setKnown(start?.number);
    setChosen(null);
  }
  const picked = chosen ?? start?.picked ?? null;
  const endSeveral = () => { setChosen(null); forgetSeveral(repo); };
  const { width, handle } = useListWidth();
  if (!overview) return error ? <ViewError title={t("cantList")} error={error} onRetry={() => void refetch()} /> : <Loading />;

  const isKnown = policy === GLOBAL || created.includes(policy) || overview.sources.some((s) => s.source === policy) || overview.others.some((o) => o.target === policy);
  // On a phone the list comes first; elsewhere Global is open beside it.
  const open = isKnown ? policy : phone ? null : GLOBAL;
  const go = async (target: string) => {
    if (target !== open && (!open || await mayLeave(repo, open))) change({ policy: target }, true);
  };
  const several = () => {
    if (picked) return endSeveral();
    if (countAll(drafts)) return notifyWarning(t("several.saveFirst"));
    setChosen([]);
  };
  const title = [t("sources", { count: overview.sources.length }), overview.global.defined && t("andGlobal")].filter(Boolean).join(" + ");
  const items: ToolItem[] = [
    { id: "title", info: <><b className="text-sm font-medium text-fg">{t("title")}</b> <span className="ml-1">{title}</span></>, text: title, leaves: 1 },
    ...(overview.stale ? [{ id: "stale", node: <Pill tone="warn" tip={t("staleTip")}>{t("stale")}</Pill> }] : []),
    { id: "filter", end: true, ...(phone && { least: 8 }), node: <Input value={filter} onChange={(e) => setFilter(e.target.value)} type="search" placeholder={t("filter")} aria-label={t("filter")} data-testid="policy-filter" className="h-(--ctl-h) w-52 shrink-0 bg-surface text-xs phone:w-full" /> },
    ...(picked ? [] : [{ id: "new", button: t("create.button"), end: true, leaves: 5, testId: "new-policy", run: () => showNewPolicy(repo, (target) => void go(target)) }]),
    { id: "several", button: t(picked ? "several.on" : "several.button"), end: true, leaves: 4, testId: "edit-several", on: picked !== null, run: several },
    { id: "refresh", button: t("refresh"), icon: ArrowClockwise, end: true, leaves: 2, busy: isFetching, run: refresh },
    { id: "backups", button: t("backups.button"), end: true, leaves: 3, testId: "policy-backups", run: () => showPolicyBackups(repo) },
    { id: "help", end: true, node: <Help docs="policies">{t("oneHelp")}</Help> },
    { id: "layout", end: true, node: <LayoutSwitch /> },
    ...(countAll(drafts) ? [{ id: "drafts", end: true, node: <span className="flex shrink-0 gap-1.5"><DraftButtons repo={repo} /></span> }] : []),
  ];
  const list = (
    <PolicyList repo={repo} overview={overview} filter={filter} open={open} onOpen={(target) => void go(target)} picked={picked} onPick={(target) => { if (picked) setChosen(picked.includes(target) ? picked.filter((x) => x !== target) : [...picked, target]); }} />
  );
  const editor = picked ? <Several key={start?.number ?? "empty"} repo={repo} picked={picked} start={start?.values} onDone={endSeveral} /> : open && <One repo={repo} target={open} onGo={(target) => void go(target)} />;
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} label={t("title")} />
      {phone ? (
        <div className="min-h-0 flex-1 overflow-auto">
          {open && !picked ? <><Button look="quiet" icon={ArrowLeft} className="mb-2" onClick={() => void mayLeave(repo, open).then((may) => { if (may) change({ policy: "" }, true); })}>{t("list.back")}</Button>{editor}</>
            : <div className="space-y-3"><div className="rounded-md border border-bd bg-surface">{list}</div>{picked && editor}</div>}
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 gap-1">
          <nav aria-label={t("title")} data-testid="policy-list" className="shrink-0 overflow-auto rounded-md border border-bd bg-surface py-1" style={{ width }}>{list}</nav>
          {handle}
          {/* A policy opens at its top, not where the one before was left. */}
          <Settling id={picked ? "several" : open ?? ""} className="min-w-0 flex-1 overflow-auto">{editor}</Settling>
        </div>
      )}
    </section>
  );
}
