import { ArrowUp } from "@phosphor-icons/react";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { desktopApp } from "@/boot";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { hostQuery } from "@/data/host";
import { i18next } from "@/text/i18n";
import { Button } from "@/ui/Button";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { notifyInfo, notifyWarning } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Input, Note } from "@/ui/parts";

interface Folders { path: string; parent: string; folders: { name: string; path: string }[]; truncated: boolean }

const foldersQuery = (path: string) => queryOptions({
  queryKey: appKey("folders", path),
  queryFn: async ({ signal }): Promise<Folders> => {
    const found = await api.get("/api/actions/folders", { query: { path }, signal }) as Folders;
    // One root (Linux and Docker without other disks): open it instead of listing just "/".
    const [only, ...others] = found.folders;
    return !path && !found.path && only && !others.length ? await api.get("/api/actions/folders", { query: { path: only.path }, signal }) as Folders : found;
  },
  staleTime: 0,
  placeholderData: (before) => before,
});

function Choose({ path, onChoose }: { path: string; onChoose: (path: string) => void }) {
  const { t } = useTranslation(["folders", "common"]);
  const close = useClosePanel();
  return (
    <>
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="primary" disabled={!path} onClick={() => { onChoose(path); close(); }}>{t("choose")}</Button>
    </>
  );
}

/** The folders of the computer KopiaLens runs on, for a browser on another one or in front of Docker. */
function FolderBrowser({ initial, onDone }: { initial: string; onDone: (path: string | null) => void }) {
  const { t } = useTranslation("folders");
  const [path, setPath] = useState(initial);
  const [typed, setTyped] = useState<string | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const { data, error, isFetching } = useQuery(foldersQuery(path));
  const { data: host } = useQuery(hostQuery);
  const go = (next: string) => { setPath(next); setTyped(null); };
  const here = data?.path ?? "";
  return (
    <Panel id="folders" size="medium" title={t("title")} onClose={() => onDone(chosen)} footer={{ end: <Choose path={here} onChoose={setChosen} /> }}>
      <form className="sticky top-0 flex items-center gap-2 border-b border-bd bg-surface p-3" onSubmit={(e) => { e.preventDefault(); go(typed ?? here); }}>
        <Button icon={ArrowUp} disabled={!here} title={t("upTip")} onClick={() => go(data?.parent ?? "")}>{t("up")}</Button>
        <Input value={typed ?? here} onChange={(e) => setTyped(e.target.value)} aria-label={t("path")} placeholder={t(host?.os === "windows" ? "pathHintWindows" : "pathHint")} spellCheck={false} className="font-mono" />
        <Button type="submit">{t("go")}</Button>
      </form>
      {/* The same height for every folder, so nothing jumps on the way through them. */}
      <div className="min-h-72">
      {error && <p role="alert" className="px-4 pt-3 text-xs text-danger">{error.message}</p>}
      {data && !isFetching && !error && data.folders.length === 0 && <Note className="p-4">{t(here ? "empty" : "noDrives")}</Note>}
      <ul className="p-1.5" translate="no">
        {data?.folders.map((f) => (
          <li key={f.path}>
            <button type="button" onClick={() => go(f.path)} className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left hover:bg-hover touch:py-2.5">
              <ItemIcon path={f.path} folder /><span className="truncate">{f.name}</span>
            </button>
          </li>
        ))}
      </ul>
      {data?.truncated && <Note className="p-4 pt-0">{t("truncated")}</Note>}
      </div>
    </Panel>
  );
}

const browse = (initial: string) => new Promise<string | null>((resolve) => {
  showPanel((close) => <FolderBrowser initial={initial} onDone={(path) => { close(); resolve(path); }} />);
});

async function choose(initial: string): Promise<string | null> {
  const dialog = desktopApp?.dialog;
  if (dialog) {
    return dialog.open({ directory: true, defaultPath: initial || undefined })
      .catch((error: unknown) => { notifyWarning(i18next.t("folders:cantOpen", { reason: String(error) })); return null; });
  }
  const host = await queryClient.ensureQueryData(hostQuery);
  if (host.folder_picker !== "native") return browse(initial);
  notifyInfo(i18next.t("folders:lookForWindow"));
  try {
    return (await api.post("/api/actions/browse-folder", { initial: initial || null }) as { path?: string | null }).path ?? null;
  } catch {
    return browse(initial); // the system's window can't open here
  }
}

let picking = false;

/** Asks for a folder on the computer KopiaLens runs on. One window at a time; null when it was cancelled. */
export async function pickFolder(initial = ""): Promise<string | null> {
  if (picking) return null;
  picking = true;
  try {
    return await choose(initial);
  } finally {
    picking = false;
  }
}
