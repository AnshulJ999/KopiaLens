import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api, ApiError } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appQuery, repoKind } from "@/data/app";
import { appKey, repoKey } from "@/data/areas";
import { runsHere } from "@/data/backups";
import { engineQuery } from "@/data/engine";
import { newSnapshotQuery } from "@/data/newSnapshot";
import { clientQuery, folderOf, ownerOf, sourcesQuery } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { usePolicyName } from "@/panels/exclude/names";
import { startJob } from "@/panels/job/job";
import { showPolicyFor } from "@/panels/policy/PolicyPanel";
import { Select } from "@/panels/settings/controls";
import { usePolicyWords } from "@/panels/source/policyWords";
import { useRulesLine } from "@/panels/thing/rules";
import { dashboardQuery } from "@/screens/dashboard/data";
import { reasonsQuery, whyQuery } from "@/screens/excluded/data";
import type { Row } from "@/screens/excluded/table";
import { inWords, ofFile, placesOf } from "@/screens/excluded/why";
import { addFolder, isInside, isSame } from "@/screens/newbackup/choices";
import { NotSaved, savePolicies } from "@/screens/newbackup/finish";
import { openNewBackup } from "@/screens/newbackup/open";
import { useRoom } from "@/screens/newbackup/parts/Warnings";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { notify, notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards, FactList, List } from "@/ui/panel/parts";
import { Callout, Check, Note, Segments } from "@/ui/parts";

/** What has to change so that some rules and limits don't keep a folder out any more, and what that adds. */
const planQuery = (repo: string, { path, drive }: Row, rules: readonly string[], limits: readonly string[], onlyHere: boolean) => queryOptions({
  queryKey: repoKey("excluded", repo, "include-plan", path, drive, rules, limits, onlyHere),
  queryFn: ({ signal }) => api.post("/api/excluded/include-plan", { path, repo, ...(drive && { drive }), rules: [...rules], limits: [...limits], only_here: onlyHere }, { signal }),
  placeholderData: keepPreviousData,
});
const commandQuery = (path: string) => queryOptions({
  queryKey: appKey("include-commands", path),
  queryFn: async ({ signal }) => (await api.get("/api/excluded/include-cmds", { query: { path }, signal })).commands,
});

/** Starts a backup the way the repository's backups run. */
function useStart(repo: string) {
  const { data: byServer = false } = useQuery({ ...engineQuery, select: (s) => runsHere(s.repos.find((r) => r.repo === repo)) });
  return (source: string, isFirst: boolean) => startJob("snapshot_create", repo, byServer ? { source, via_server: true, first: isFirst } : { source, description: "" }, folderOf(source));
}

function Cancel() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("cancel")}</Button>;
}

interface Part { id: string; kind: "rule" | "cache" | "too_large"; rule: string | null; files: number; bytes: number; /** The ignore file it stands in, which no policy overrules. */ file: string | null }

type Plan = Extract<Answer<"/api/excluded/include-plan", "post">, { source: string }>;

function RuleButtons({ repo, plan, rules, isReady }: { repo: string; plan: Plan | undefined; /** The ones that are to go. */ rules: readonly string[]; isReady: boolean }) {
  const { t } = useTranslation("excluded");
  const close = useClosePanel();
  const off = useWhyOff(repo, "non_destructive");
  const policyName = usePolicyName(repo);
  const start = useStart(repo);
  const [busy, setBusy] = useState(false);
  const save = async (starts: boolean) => {
    if (!plan) return;
    const changes = plan.writes.map((w) => [policyName(w.target), [
      ...w.remove.map((rule) => t("backUp.without", { rule })), ...(w.copies ? [t("backUp.copies", { count: w.add.length, policy: policyName(w.copies), rules: rules.join(", ") })] : w.add.map((rule) => t("backUp.with", { rule }))),
      ...("files.ignoreCacheDirs" in w.fields ? [t("backUp.caches")] : []), ...("files.maxFileSize" in w.fields ? [t("backUp.anySize")] : []),
    ].join(", ")] as const);
    if (!await ask({ title: t("backUp.ask"), facts: [...changes, [t("backUp.added"), format.size(plan.added[1])]], note: [...plan.writes.flatMap((w) => (w.copies ? [t("backUp.apartFrom", { policy: policyName(w.copies) })] : [])), t("backUp.policiesFirst")].join(" "), confirm: t(starts ? "backUp.saveAndStart" : "backUp.save") })) return;
    setBusy(true);
    try {
      await savePolicies(repo, plan.writes.map(({ target, add, remove, fields }) => ({ target, add, remove, fields })), folderOf(plan.source));
      if (starts) await start(plan.source, false);
      else notify(t("backUp.saved"));
      close();
    } catch (error) {
      if (error instanceof NotSaved) notifyFailure(new Error(t("backUp.notSaved", { policy: policyName(error.target), reason: error.message })));
      else notifyFailure(error);
      setBusy(false);
    }
  };
  const isOff = !isReady || busy || off !== null;
  return (
    <>
      <Cancel />
      <Button data-testid="include-save" disabled={isOff} title={off ?? undefined} onClick={() => void save(false)}>{t("backUp.save")}</Button>
      <Button look="primary" data-testid="include-start" disabled={isOff} title={off ?? undefined} onClick={() => void save(true)}>{t("backUp.saveAndStart")}</Button>
    </>
  );
}

/** Where it goes, when there is more than one repository to choose from. */
function To({ repo, onRepo }: { repo: string; onRepo: (repo: string) => void }) {
  const { t } = useTranslation("excluded");
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos.filter((r) => repoKind(r) === "kopia" && !r.demo) });
  const [only] = repos;
  return repos.length > 1
    ? <Select value={repo} aria-label={t("backUp.to")} data-testid="include-repo" onChange={(e) => onRepo(e.target.value)} className="h-7 max-w-72 text-xs">{repos.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}</Select>
    : <span translate="no">{only?.name}</span>;
}

interface Way { repo: string; onRepo: (repo: string) => void; row: Row; onClose: () => void }

/** It is part of a backup, and rules leave some of it out, or all. */
function Rules({ repo, onRepo, row, source, whole, onClose, onApart }: Way & { source: string; /** The rule that leaves all of it out. */ whole: string | null; onApart: () => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const folder = useQuery({ ...reasonsQuery(repo, row.path, row.drive), enabled: row.folder });
  const file = useQuery({ ...whyQuery(repo, row), enabled: !row.folder });
  const own = row.folder ? null : ofFile(row);
  const { error } = row.folder ? folder : file;
  const isLoading = row.folder ? !folder.data : !file.data;
  const reasons: Part[] = (own ? [{ ...own, files: 1, bytes: row.total, repos: file.data?.repos ?? [] }] : folder.data?.reasons ?? []).flatMap((r): Part[] => {
    if (r.kind === "missed" || r.kind === "nowhere") return [];
    const places = placesOf(r.repos).filter((p) => p.repo === repo);
    if (r.kind === "rule" && !places.length) return [];
    return [{ id: `${r.kind} ${r.rule ?? ""}`, kind: r.kind, rule: r.rule, files: r.files, bytes: r.bytes, file: places.length && places.every((p) => p.file) ? places[0]?.file ?? null : null }];
  });
  // The reasons are those of the closest backup. When another repository leaves all of it out, its rule isn't among them
  const isUnnamed = whole !== null && !isLoading && !reasons.some((p) => p.rule === whole);
  const parts: Part[] = isUnnamed ? [{ id: `rule ${whole}`, kind: "rule", rule: whole, files: row.files, bytes: row.total, file: null }, ...reasons] : reasons;
  const [ticked, setTicked] = useState<ReadonlySet<string> | null>(null);
  // A single reason is the one that was meant
  const on = ticked ?? new Set(parts.length === 1 && !parts[0]?.file ? [parts[0]?.id ?? ""] : whole ? [`rule ${whole}`] : []);
  const picked = parts.filter((p) => on.has(p.id));
  const [reach, setReach] = useState<"here" | "all">("here");
  const plan = useQuery({ ...planQuery(repo, row, picked.flatMap((p) => (p.kind === "rule" && p.rule ? [p.rule] : [])), picked.flatMap((p) => (p.kind === "rule" ? [] : [p.kind])), reach === "here"), enabled: picked.length > 0 });
  const answer = picked.length && !plan.isPlaceholderData ? plan.data : undefined;
  const known = answer?.source ? answer : undefined;
  // Whoever makes the backups
  const { data: next } = useQuery({ ...dashboardQuery(repo), select: (s) => s.rows.find((r) => r.source === source)?.next_snapshot ?? null });
  const free = useRoom(repo);
  const off = useWhyOff(repo, "non_destructive");
  const waits = (["new", "changed"] as const).flatMap((state) => { const [n, bytes] = row.states?.[state] ?? [0, 0]; return n ? [t(`excluded:backUp.waits.${state}`, { size: format.size(bytes) })] : []; });
  const toggle = (id: string) => { const now = new Set(on); if (!now.delete(id)) now.add(id); setTicked(now); };
  return (
    <Panel id="back-up" size="large" title={t("excluded:backUp.title")} subtitle={<span translate="no" className="font-mono">{row.path}</span>} docs="excluded" onClose={onClose}
      footer={{ start: <Note className="phone:hidden">{t("excluded:backUp.policiesFirst")}</Note>, end: <RuleButtons repo={repo} plan={known} rules={picked.flatMap((p) => p.rule ?? [])} isReady={!!known && known.added[0] > 0} /> }}>
      <div className="space-y-3.5 p-4">
        {off && <Callout>{off}</Callout>}
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 text-xs"><span>{t("excluded:backUp.partOf", { folder: folderOf(source) })}</span><To repo={repo} onRepo={onRepo} /></div>
        {error && <Callout danger role="alert">{error.message}</Callout>}
        {isLoading && !error && <Note aria-live="polite">{t("excluded:why.looking")}</Note>}
        {parts.length > 0 && (
          <div className="space-y-1.5">
            <p className="text-xs font-medium">{t("excluded:backUp.tick")}</p>
            <List className="max-h-64 phone:max-h-72" data-testid="include-parts">
              {parts.map((p) => (
                <li key={p.id} className="border-b border-bd last:border-b-0 even:bg-surface2">
                  <Check checked={on.has(p.id)} disabled={p.file !== null} onChange={() => toggle(p.id)} className={cn("px-2.5 py-1.5", p.file !== null && "opacity-60")}>
                    <span className="min-w-0 flex-1"><span translate={p.kind === "rule" ? "no" : undefined} title={p.rule ?? undefined} className={cn("block truncate", p.kind === "rule" && "font-mono")}>{inWords(p)}</span>{p.file && <span className="block text-muted">{t("excluded:backUp.inFile", { file: p.file })}</span>}</span>
                    <span className="shrink-0 text-muted tabular-nums">{t("files:count", { count: p.files, shown: format.count(p.files) })}</span><b className="w-17 shrink-0 text-right font-medium tabular-nums">{format.size(p.bytes)}</b>
                  </Check>
                </li>
              ))}
            </List>
            {waits.length > 0 && <Note>{t("excluded:backUp.waits.line", { parts: waits.join(", ") })}</Note>}
          </div>
        )}
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-xs">
          <span className="text-muted">{t("excluded:backUp.reach.label")}</span>
          <Segments label={t("excluded:backUp.reach.label")} data-testid="include-reach" value={reach} choices={(["here", "all"] as const).map((id) => ({ id, label: t(`excluded:backUp.reach.${id}`) }))} onChoose={setReach} />
        </div>
        <div className={cn(plan.isPlaceholderData && picked.length > 0 && "opacity-60")} aria-live="polite">
          <Cards>
            <Card field="added" look={known?.added[0] ? "ok" : "plain"} name={t("excluded:backUp.added")} value={!picked.length ? "–" : known ? format.size(known.added[1]) : "…"} />
            <Card field="files" name={t("excluded:columns.files")} value={!picked.length ? "–" : known ? format.count(known.added[0]) : "…"} />
            <Card field="free" name={t("excluded:backUp.free")} value={free === null ? "–" : format.size(free)} />
            <Card field="next" name={t("excluded:backUp.next")} value={next ? format.time(next).shown : "–"} />
          </Cards>
        </div>
        {plan.error && <Callout danger role="alert">{plan.error.message}</Callout>}
        {known && known.added[0] > 0 && free !== null && known.added[1] > free && <Callout danger>{t("excluded:backUp.tight")}</Callout>}
        {known && known.elsewhere[0] > 0 && <Callout data-testid="include-elsewhere">{t("excluded:backUp.elsewhere", { size: format.size(known.elsewhere[1]) })}</Callout>}
        {known && reach === "all" && known.others > 0 && <Callout>{t("excluded:backUp.others", { count: known.others })}</Callout>}
        {known && known.stays[0] > 0 && <Note className="text-warn" data-testid="include-stays">{t("excluded:backUp.stays", { size: format.size(known.stays[1]), reasons: known.stays_for.map(inWords).join(", ") })}</Note>}
        {whole && <Note>{t("excluded:backUp.apartAbout")} <button type="button" data-testid="include-apart" className="tap underline underline-offset-2 hover:text-fg" onClick={onApart}>{t("excluded:backUp.apart")}</button></Note>}
      </div>
    </Panel>
  );
}

function StartButton({ repo, source, isFirst, off }: { repo: string; source: string; isFirst: boolean; off: string | null }) {
  const { t } = useTranslation("excluded");
  const close = useClosePanel();
  const start = useStart(repo);
  const [busy, setBusy] = useState(false);
  const run = async () => { setBusy(true); const id = await start(source, isFirst); setBusy(false); if (id) close(); };
  return <Button look="primary" data-testid="include-start" disabled={!source || busy || off !== null} title={off ?? undefined} onClick={() => void run()}>{t("backUp.start")}</Button>;
}

function MoreChoices({ repo, path }: { repo: string; path: string }) {
  const { t } = useTranslation("excluded");
  const close = useClosePanel();
  return <Button data-testid="include-more" onClick={() => { close(); addFolder(path); openNewBackup(repo); }}>{t("backUp.more")}</Button>;
}

/** No backup of the repository has it, or it is to get one of its own. */
function Fresh({ repo, onRepo, row, onClose }: Way) {
  const { t } = useTranslation(["excluded", "sources", "common"]);
  const { data, error } = useQuery(newSnapshotQuery(repo, row.path));
  const { data: commands } = useQuery(commandQuery(row.path));
  const words = usePolicyWords();
  const policyName = usePolicyName(repo);
  const free = useRoom(repo);
  const off = useWhyOff(repo, "non_destructive");
  const check = data?.ok ? data : null;
  const problem = error?.message ?? (data && !data.ok ? data.error : "");
  const command = commands?.find((c) => c.repo === repo)?.command;
  return (
    <Panel id="back-up" size="medium" title={t("excluded:backUp.title")} subtitle={<span translate="no" className="font-mono">{row.path}</span>} docs="new-backup" onClose={onClose}
      footer={{ start: command && <Button look="quiet" onClick={() => copyText(command)}>{t("common:copyCommand")}</Button>, end: <><Cancel /><MoreChoices repo={repo} path={row.path} /><StartButton repo={repo} source={check?.source ?? ""} isFirst={!check?.snapshots} off={off} /></> }}>
      <div className="space-y-3.5 p-4">
        {off && <Callout>{off}</Callout>}
        <Cards three>
          <Card field="total" name={t("excluded:backUp.size")} value={format.size(row.total)} />
          <Card field="files" name={t("excluded:columns.files")} value={format.count(row.files)} />
          <Card field="free" name={t("excluded:backUp.free")} value={free === null ? "–" : format.size(free)} />
        </Cards>
        <FactList rows={[
          [t("excluded:backUp.to"), <To key="to" repo={repo} onRepo={onRepo} />],
          ...(check ? [
            [t("excluded:backUp.runs"), words.schedule(check.policy)], [t("excluded:backUp.keeps"), words.keeps(check.policy)],
            [t("excluded:backUp.rules"), check.policy.rules ? t("excluded:backUp.rulesOf", { count: check.policy.rules, policy: policyName(check.policy.from) }) : t("excluded:backUp.noRules")],
          ] as const : []),
        ]} />
        {problem && <Callout danger role="alert">{problem}</Callout>}
        {free !== null && row.total > free && <Callout danger>{t("excluded:backUp.tight")}</Callout>}
      </div>
    </Panel>
  );
}

/** Nothing keeps it out: it is newer than the last backup, or changed since. `unread`: the repository whose rules nobody could read. */
function Waiting({ repo, onRepo, row, source, unread, onClose }: Way & { source: string; unread: string | null }) {
  const { t } = useTranslation(["excluded", "drives"]);
  const off = useWhyOff(repo, "non_destructive");
  return (
    <Panel id="back-up" size="small" title={t("backUp.title")} subtitle={<span translate="no" className="font-mono">{row.path}</span>} onClose={onClose} footer={{ end: <><Cancel /><StartButton repo={repo} source={source} isFirst={false} off={off} /></> }}>
      <div className="space-y-3 p-4 text-xs">
        {off && <Callout>{off}</Callout>}
        <div className="flex flex-wrap items-center gap-2"><span className="min-w-0 break-words">{t("backUp.partOf", { folder: folderOf(source) })}</span><To repo={repo} onRepo={onRepo} /></div>
        <p>{unread === null ? t("backUp.nothingOut") : t("drives:without.rules", { names: unread })}</p>
      </div>
    </Panel>
  );
}

/** On a drive without a list nobody knows which files are left out, only what reaches the folder itself. */
function Unlisted({ repo, onRepo, row, source, onClose }: Way & { source: string }) {
  const { t } = useTranslation(["excluded", "policy"]);
  const rules = useRulesLine(repo, source, row.path, row.folder);
  const off = useWhyOff(repo, "non_destructive");
  return (
    <Panel id="back-up" size="medium" title={t("excluded:backUp.title")} subtitle={<span translate="no" className="font-mono">{row.path}</span>} docs="excluded" onClose={onClose}
      footer={{ end: <><Cancel /><Button data-testid="include-policy" onClick={() => void showPolicyFor(repo, source, row.path)}>{t("policy:open")}</Button><StartButton repo={repo} source={source} isFirst={false} off={off} /></> }}>
      <div className="space-y-3 p-4 text-xs">
        {off && <Callout>{off}</Callout>}
        <div className="flex flex-wrap items-center gap-2"><span className="min-w-0 break-words">{t("excluded:backUp.partOf", { folder: folderOf(source) })}</span><To repo={repo} onRepo={onRepo} /></div>
        <p>{rules}</p>
        <Note>{t("excluded:backUp.unlisted")}</Note>
      </div>
    </Panel>
  );
}

const longest = <S extends { source: string }>(sources: readonly S[]): S | undefined => sources.toSorted((a, b) => folderOf(b.source).length - folderOf(a.source).length)[0];

function BackUp({ repo: open, row, onClose }: { repo: string; row: Row; onClose: () => void }) {
  const { t } = useTranslation("excluded");
  const [chosen, setChosen] = useState<string | null>(null);
  const [apart, setApart] = useState(false);
  const { data, error } = useQuery(whyQuery(open, row));
  const holding = data?.repos.filter((r) => r.sources.length) ?? [];
  const repo = chosen ?? (holding.some((r) => r.repo === open) ? open : holding[0]?.repo ?? open);
  const way = { repo, onRepo: setChosen, row, onClose };
  const hasNoList = error instanceof ApiError && error.status === 404;
  const { data: sources } = useQuery({ ...sourcesQuery(repo), enabled: hasNoList });
  const { data: mine } = useQuery({ ...clientQuery(repo), enabled: hasNoList });
  if (hasNoList && sources && mine !== undefined) {
    const holds = longest(sources.filter((s) => ownerOf(s) === mine && (isSame(row.path, folderOf(s)) || isInside(row.path, folderOf(s)))).map((source) => ({ source })));
    return holds ? <Unlisted key={repo} {...way} source={holds.source} /> : <Fresh key={repo} {...way} />;
  }
  if (!data) return <Panel id="back-up" size="medium" title={t("backUp.title")} subtitle={<span translate="no" className="font-mono">{row.path}</span>} onClose={onClose}>{error && !hasNoList ? <Callout danger role="alert" className="m-4">{error.message}</Callout> : <Note aria-live="polite" className="p-4">{t("why.looking")}</Note>}</Panel>;
  const around = longest(holding.find((r) => r.repo === repo)?.sources ?? []);
  if (!around || apart) return <Fresh key={repo} {...way} />;
  const isLeftOut = row.folder ? (row.states?.left_out?.[0] ?? 0) > 0 || around.why !== null : around.why !== null || row.limit !== null;
  const unread = data.without.find((w) => w.repo === repo);
  if (!isLeftOut) return <Waiting key={repo} {...way} source={around.source} unread={unread ? unread.name ?? unread.repo : null} />;
  return <Rules key={repo} {...way} source={around.source} whole={row.folder ? around.why?.rule ?? null : null} onApart={() => setApart(true)} />;
}

/** Gets something that isn't backed up into a backup: past the rules that leave it out, or with a backup of its own. */
export const showBackUp = (repo: string, row: Row): void => showPanel((close) => <BackUp repo={repo} row={row} onClose={close} />);
