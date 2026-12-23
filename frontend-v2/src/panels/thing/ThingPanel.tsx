import { ArrowLeft, Cards as CardsIcon, Rows } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { deleteItems, excludeItems, pruneItem, restoreItems } from "@/actions/changes";
import { downloadItem, mountItem } from "@/actions/fetchFile";
import { showInSearch } from "@/actions/files";
import type { Item } from "@/actions/holders";
import { backTo, closeThing, type OpenThing, useOpenThing } from "@/address/panel";
import { useOpenPlace } from "@/address/place";
import { hostQuery } from "@/data/host";
import { useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { useIsPhone } from "@/look/layout";
import { showPolicy, showPolicyFor } from "@/panels/policy/PolicyPanel";
import { showDeleteFiles } from "@/panels/remove/DeleteFiles";
import { savePrefs, usePref } from "@/state/prefs";
import { Button, IconButton } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { notifyFailure } from "@/ui/notice";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { PanelTabs, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import { ProMark } from "@/ui/pro";
import { Settling } from "@/ui/Settling";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { SafePanel } from "@/ui/panel/SafePanel";
import { ViewError } from "@/ui/ViewError";
import { folderPolicyQuery } from "./data";
import { FileBreakdown, FileCards, FileChunks, FileCopies, FileHistory, FileHolders, FileVersions, useFile, VersionSizes } from "./File";
import { HoldingSnapshots, RemoveFile } from "./FileActions";
import { FolderBackedUpBy, FolderBiggest, FolderCards, FolderContents, FolderHistory, FolderTypes, useFolder } from "./Folder";
import { RuleIdeas } from "./RuleIdeas";

const FILE_TABS = ["overview", "storage", "versions", "actions"] as const;
const FOLDER_TABS = ["overview", "backedby", "contents", "actions"] as const;
type Tab = (typeof FILE_TABS)[number] | (typeof FOLDER_TABS)[number];

interface View {
  repo: string;
  thing: OpenThing;
  tab: Tab;
  setTab: (tab: Tab) => void;
  /** Everything on one page instead of tabs. */
  onePage: boolean;
}
interface Drawn {
  subtitle: ReactNode;
  help: string;
  docs: string;
  cards: ReactNode;
  tabs: readonly Tab[];
  body: ReactNode;
  tools: ToolItem[];
  problem: ReactNode;
}

const PANEL = "thing";

/** The way back through the panels this one was opened from. */
function Trail({ trail, here }: { trail: readonly OpenThing[]; here: string }) {
  const { t } = useTranslation("common");
  if (!trail.length) return null;
  return (
    <nav aria-label={t("back")} className="mb-1 flex flex-wrap items-center gap-1.5 text-xs">
      <Button look="quiet" icon={ArrowLeft} className="-ml-1.5 h-5.5 px-1.5" onClick={() => backTo(trail.length - 1)}>{t("back")}</Button>
      {trail.map((step, i) => (
        // The same thing can be on the way twice.
        // oxlint-disable-next-line react/no-array-index-key
        <span key={i} className="flex min-w-0 items-center gap-1.5"><button type="button" title={step.path} onClick={() => backTo(i)} className="max-w-56 truncate text-link hover:underline">{nameOf(step.path) || step.path}</button><span aria-hidden className="text-faint">›</span></span>
      ))}
      <span className="max-w-56 truncate font-medium">{here}</span>
    </nav>
  );
}

function LayoutSwitch({ onePage }: { onePage: boolean }) {
  const { t } = useTranslation("thing");
  return <IconButton icon={onePage ? CardsIcon : Rows} label={t(onePage ? "layout.toTabs" : "layout.toPage")} data-testid="layout-switch" onClick={() => void savePrefs({ panel_layout: onePage ? "tabbed" : "classic" }).catch(notifyFailure)} />;
}

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function usePolicyTool(repo: string, source: string | null, path: string): ToolItem {
  const { t } = useTranslation("policy");
  return { id: "policy", button: t("open"), look: "quiet", tip: t("openTip"), leaves: 2, testId: "action-policy", run: () => void showPolicyFor(repo, source, path) };
}

/** What both kinds of panel share around their content. */
function Frame({ view: { repo, thing, tab, setTab, onePage }, drawn: { subtitle, help, docs, cards, tabs, body, tools, problem } }: { view: View; drawn: Drawn }) {
  const { t } = useTranslation(["thing", "common"]);
  const phone = useIsPhone();
  const { trail } = useOpenThing();
  const strip = !onePage && !problem && <PanelTabs value={tab} onChange={setTab} tabs={tabs.map((id) => ({ id, label: t(`tabs.${id}`) }))} />;
  // On a phone the figures scroll away, or there would be little room for what they are about.
  const fixed = !onePage && !phone && !problem;
  return (
    <Panel id={PANEL} size="wide" tall title={<span translate="no" className="break-all">{thing.path}</span>} above={<Trail trail={trail} here={nameOf(thing.path)} />} help={help} docs={docs} subtitle={subtitle} onClose={closeThing}
      tools={<LayoutSwitch onePage={onePage} />} place={`${repo}|${thing.kind}|${thing.source}|${thing.path}|${onePage ? "" : tab}|${trail.length}`}
      top={(fixed || strip) && <>{fixed && <div className="px-4 pt-3 pb-2">{cards}</div>}{strip}</>}
      footer={{ bar: <Toolbar label={t("tools")} items={[...tools, { id: "close", end: true, node: <CloseButton /> }]} /> }}>
      <div className="space-y-4 p-4">{problem || <>{!fixed && cards}<Settling id={`${keyOf(thing)}|${tab}`} className="space-y-4">{body}</Settling></>}</div>
    </Panel>
  );
}

function useChangeTools(item: Item): { exclude: ToolItem; remove: ToolItem; both: ToolItem } {
  const { t } = useTranslation("files");
  const { markedFeatures } = usePermissions(item.repo);
  return {
    exclude: { id: "exclude", button: t("exclude"), end: true, leaves: 5, testId: "action-exclude", run: () => void excludeItems([item]) },
    remove: { id: "delete", button: t(item.folder ? "deleteFolderShort" : "deleteShort"), look: "danger", end: true, leaves: 7, testId: "action-delete", pro: markedFeatures.has("remove"), run: () => void deleteItems([item]) },
    both: { id: "both", button: t("excludeDelete"), look: "danger", end: true, leaves: 4, testId: "action-exclude-delete", pro: markedFeatures.has("exclude_delete"), run: () => void excludeItems([item], "delete") },
  };
}

function FilePanel({ view, source }: { view: View; source: string }) {
  const { t } = useTranslation(["thing", "files", "common", "remove"]);
  const { repo, thing: { path }, tab, onePage } = view;
  const at = { repo, source, path };
  const file = useFile(at);
  const sourceName = useSourceName(repo);
  const { data: host } = useQuery(hostQuery);
  const item: Item = { repo, path, folder: false, source };
  const { exclude, remove, both } = useChangeTools(item);
  const policy = usePolicyTool(repo, source, path);
  const { versions, copies } = file;
  const oldest = versions.at(-1);
  const shows = (id: Tab) => onePage || tab === id;
  const prune = versions.length > 1 && <Button className="h-5.5" data-testid="action-prune" onClick={() => void pruneItem(item)}>{t("files:pruneVersions")} <ProMark feature="prune" repo={repo} /></Button>;
  const copiesToo = <Button look="danger" title={t("copies.deleteTip")} onClick={() => showDeleteFiles(repo, [{ source, full_path: path }], { method: "snapshots", copies: true })}>{t("copies.delete")}</Button>;
  const parts = {
    overview: <><FileHistory at={at} view={file} /><FileHolders at={at} file={file.file} /></>,
    storage: <><FileBreakdown at={at} /><FileChunks at={at} file={file.file} /><FileCopies at={at} view={file} action={copiesToo} /></>,
    versions: <><VersionSizes versions={versions} /><FileVersions at={at} versions={versions} whole={!onePage} actions={prune} onRestore={(v) => restoreItems([item], v)} /></>,
    actions: <><RemoveFile at={at} /><HoldingSnapshots at={at} /><RuleIdeas repo={repo} thing={{ path, folder: false, source }} /></>,
  };
  const body = !file.isLoading && FILE_TABS.filter(shows).map((id) => <div key={id} className="space-y-4">{parts[id]}</div>);
  return (
    <Frame view={view} drawn={{
      help: t("help.file"), docs: "file-panel", cards: <FileCards view={file} />, tabs: FILE_TABS, body: body || <Note aria-live="polite">{t("loading")}</Note>,
      subtitle: <><span translate="no" className="font-mono">{sourceName(source)}</span>{oldest && ` · ${t("since", { when: format.day(oldest.start_time) })} · ${t("versionCount", { count: versions.length, shown: format.count(versions.length) })}`}{copies > 0 && ` · ${t("copiesElsewhere", { count: copies, shown: format.count(copies) })}`}</>,
      problem: file.error ? <ViewError title={t("failed")} error={file.error} onRetry={file.retry} /> : file.isMissing && <Note>{t("missing")}</Note>,
      tools: [
        { id: "mount", button: t(host?.can_open ? "mountOpen" : "mount"), tip: host?.can_open ? t("mountOpenTip", { app: host.file_manager ?? "" }) : t("mountTip"), leaves: 2, testId: "action-mount", run: () => void mountItem(item) },
        { id: "restore", button: t("restore"), leaves: 8, testId: "action-restore", run: () => restoreItems([item]) },
        { id: "download", button: t("download"), tip: t("downloadTip"), leaves: 3, testId: "action-download", run: () => void downloadItem(item) },
        { id: "copy", button: t("files:copyPath"), look: "quiet", leaves: 1, testId: "action-copy-path", run: () => copyText(path) },
        policy, exclude, remove, both,
      ],
    }} />
  );
}

function FolderPanel({ view }: { view: View }) {
  const { t } = useTranslation(["thing", "files", "policy"]);
  const { repo, thing: { path, source }, tab, onePage } = view;
  const at = { repo, source, path };
  const folder = useFolder(at);
  const { folder: facts, main } = folder;
  const { data: policy } = useQuery(folderPolicyQuery(repo, main, path));
  const { data: host } = useQuery(hostQuery);
  const [inside, setInside] = useState(false);
  const item: Item = { repo, path, folder: true, source };
  const { exclude, remove, both } = useChangeTools(item);
  const { markedFeatures } = usePermissions(repo);
  const policyTool = usePolicyTool(repo, source ?? (main || null), path);
  const sourceName = useSourceName(repo);
  const policyOf = (of: string) => <Button look="quiet" className="h-5.5 shrink-0" title={t("policy:openOf", { source: sourceName(of) })} onClick={() => showPolicy(repo, of)}>{t("policy:open")}</Button>;
  const prune = () => void pruneItem(item);
  const pruneButton = <Button onClick={prune}>{t("files:pruneSnapshots")} <ProMark feature="prune" repo={repo} /></Button>;
  const ideas = <RuleIdeas repo={repo} thing={{ path, folder: true, source }} rules={policy?.ignore} />;
  const biggest = <div className="grid gap-4 @2xl:grid-cols-2"><FolderBiggest at={at} folder={facts} /><FolderTypes at={at} folder={facts} /></div>;
  const parts = {
    overview: <><FolderHistory at={at} view={folder} />{biggest}</>,
    backedby: <FolderBackedUpBy at={at} view={folder} policyButton={policyOf} />,
    contents: <FolderContents at={at} />,
    actions: (
      <>
        {ideas}
        <Section title={t("prune.title")}><Note>{t("prune.note")}</Note><div>{pruneButton}</div></Section>
        <Section title={t("deleteFolder.title")}><Note>{t("deleteFolder.note")}</Note><div><Button look="danger" onClick={() => void deleteItems([item])}>{t("files:deleteFolderShort")} <ProMark feature="remove" repo={repo} /></Button></div></Section>
      </>
    ),
  };
  const page = <><FolderHistory at={at} view={folder} />{parts.backedby}{biggest}{inside ? parts.contents : <Button onClick={() => setInside(true)}>{t("folder.showInside")}</Button>}{ideas}</>;
  return (
    <Frame view={view} drawn={{
      help: t("help.folder"), docs: "folder-panel", cards: <FolderCards view={folder} />, tabs: FOLDER_TABS, body: facts ? onePage ? page : parts[tab as (typeof FOLDER_TABS)[number]] : <Note aria-live="polite">{t("loading")}</Note>,
      subtitle: facts && `${t("folder.files", { files: t("files:count", { count: facts.files, shown: format.count(facts.files) }), deleted: format.count(facts.deleted_files) })}${facts.first_seen ? ` · ${t("since", { when: format.day(facts.first_seen) })}` : ""}`,
      problem: folder.error ? <ViewError title={t("failed")} error={folder.error} onRetry={folder.retry} /> : folder.isMissing && <Note>{t("missing")}</Note>,
      tools: [
        { id: "files", button: t("files:showFilesShort"), leaves: 3, testId: "action-show-files", run: () => showInSearch(item) },
        { id: "mount", button: t(host?.can_open ? "mountOpen" : "mount"), tip: host?.can_open ? t("folder.mountOpenTip", { app: host.file_manager ?? "" }) : t("folder.mountTip"), leaves: 2, testId: "action-mount", run: () => void mountItem(item) },
        { id: "restore", button: t("restore"), leaves: 8, testId: "action-restore", run: () => restoreItems([item]) },
        { id: "copy", button: t("files:copyPath"), look: "quiet", leaves: 1, testId: "action-copy-path", run: () => copyText(path) },
        policyTool, exclude,
        { id: "prune", button: t("files:pruneSnapshots"), end: true, leaves: 2, testId: "action-prune", pro: markedFeatures.has("prune"), run: prune },
        remove, both,
      ],
    }} />
  );
}

const keyOf = ({ kind, path, source }: OpenThing) => `${kind}|${source}|${path}`;

function Open({ repo, thing }: { repo: string; thing: OpenThing }) {
  // Going back to a panel finds it on the tab it was left on.
  const [tabs, setTabs] = useState<Readonly<Record<string, Tab>>>({});
  const key = keyOf(thing);
  const view: View = { repo, thing, tab: tabs[key] ?? "overview", setTab: (tab) => setTabs((all) => ({ ...all, [key]: tab })), onePage: usePref("panel_layout") === "classic" };
  if (thing.kind === "folder") return <FolderPanel view={view} />;
  return thing.source === null ? null : <FilePanel view={view} source={thing.source} />;
}

/** The open file's or folder's panel, which the address names. */
export function ThingHost() {
  const { thing } = useOpenThing();
  const { repo } = useOpenPlace();
  return thing && repo && <SafePanel at={keyOf(thing)} onClose={closeThing}><Open repo={repo} thing={thing} /></SafePanel>;
}
