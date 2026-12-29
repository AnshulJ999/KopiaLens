import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { addBackblaze, attach, attachedQuery, connectionsQuery, foundBackblazeQuery, type FoundConnection, storageName, whereOf } from "@/data/repoAdmin";
import { Button } from "@/ui/Button";
import { Section } from "@/ui/panel/parts";
import { Field, Input, Note } from "@/ui/parts";
import { Whole } from "@/ui/Whole";
import { type Start, useNewName } from "./ConnectForm";

/** In setup: Backblaze waits with its index, and what is about kopia only shows where that makes sense. */
export interface ForSetup {
  newcomer: boolean;
  kopiaMissing: boolean;
  /** Nothing here is about kopia. */
  onlyBackblaze?: boolean;
}

/** What is on this computer already, what of it is ticked, and the way to add that. `onAsk`: a repository that needs its password first. */
export function useFound({ onAdded, onAsk, setup }: { onAdded: (repo: Repo) => void; onAsk: (start: Start) => void; setup?: ForSetup | undefined }) {
  const found = useQuery(connectionsQuery);
  const { data: backblaze } = useQuery(foundBackblazeQuery);
  const [picked, setPicked] = useState<readonly string[]>([]);
  const [skipBackblaze, setSkipBackblaze] = useState(false);
  const newName = useNewName();
  const works = !setup?.kopiaMissing && !setup?.onlyBackblaze;
  const connections = works ? (found.data?.configs ?? []).filter((c) => !c.in_store) : [];
  const container = found.data?.container;
  const { data: attached, isLoading: isSearching } = useQuery({ ...attachedQuery, enabled: !!container?.attached.length });
  const folders = works ? (attached ?? container)?.folders.filter((f) => !f.in_store) ?? [] : [];
  const offered = !!backblaze?.found && !backblaze.added;
  const wantsBackblaze = offered && !skipBackblaze;

  /** Adds all that is ticked. What couldn't be added is said at the end, once the rest is in. Whether one of them still asks for its password. */
  const addTicked = async (): Promise<boolean> => {
    const failed: string[] = [];
    const chosen = connections.filter((c) => picked.includes(c.config_file));
    const vault = chosen.find((c) => c.folder === "blinkdisk");
    if (wantsBackblaze) await addBackblaze(!setup).then(onAdded, (e: Error) => failed.push(`Backblaze: ${e.message}`));
    for (const c of chosen.filter((x) => x !== vault)) {
      try {
        const repo = await attach({ config_file: c.config_file, name: newName(c.type, c.config, c.filename.replace(/\.config$/, ""), c.description) } as Parameters<typeof attach>[0]);
        if (repo) onAdded(repo);
      } catch (e) { failed.push(`${c.filename}: ${(e as Error).message}`); }
    }
    setPicked([]);
    // A vault's password lives in BlinkDisk's own store, so it is asked for.
    if (vault) onAsk({ provider: vault.type, fields: vault.config, name: "BlinkDisk" });
    if (failed.length) throw new Error(failed.join("\n"));
    return vault !== undefined;
  };
  return {
    isPending: found.isPending, isSearching, container, connections, folders, backblaze, works, offered, wantsBackblaze, picked, addTicked,
    hasAny: connections.length > 0 || offered || folders.length > 0, count: picked.length + (wantsBackblaze ? 1 : 0),
    toggle: (file: string) => setPicked((all) => (all.includes(file) ? all.filter((f) => f !== file) : [...all, file])),
    tickBackblaze: (on: boolean) => setSkipBackblaze(!on),
    ask: (path: string) => onAsk({ provider: "filesystem", fields: { path } }),
  };
}
type Found = ReturnType<typeof useFound>;

const ROW = "flex cursor-pointer items-start gap-3 p-3 hover:bg-hover";

function Connection({ c, picked, onToggle }: { c: FoundConnection; picked: boolean; onToggle: () => void }) {
  const { t } = useTranslation("connect");
  const where = whereOf(c.type, c.config);
  const vault = c.folder === "blinkdisk";
  return (
    <label aria-label={where || c.filename} className={ROW} data-testid="connect-found">
      <input type="checkbox" className="mt-0.5" checked={picked} onChange={onToggle} />
      <span className="min-w-0 flex-1">
        <span className="block truncate font-medium">{vault ? t("found.vault") : c.description.trim() || where || c.filename}</span>
        <Whole className="block text-xs text-muted">{[storageName(c.type), where, ...(c.kopiaui ? [t("found.kopiaui")] : []), ...(vault ? [t("found.vaultPassword")] : [])].filter(Boolean).join(" · ")}</Whole>
        {!vault && <span className="block truncate text-(length:--fs-xs) text-faint">{c.filename}</span>}
        {c.type === "server" && <span className="mt-1 block text-xs text-warn">{t("found.server")}</span>}
      </span>
    </label>
  );
}

/** The list to tick from. */
export function FoundList({ found }: { found: Found }) {
  const { t } = useTranslation("connect");
  const { backblaze, offered, wantsBackblaze, folders, connections } = found;
  return (
    <div className="divide-y divide-bd rounded-md border border-bd">
      {offered && backblaze && (
        <label aria-label="Backblaze Personal Backup" className={ROW} data-testid="connect-backblaze">
          <input type="checkbox" className="mt-0.5" checked={wantsBackblaze} onChange={(e) => found.tickBackblaze(e.target.checked)} />
          <span className="min-w-0 flex-1"><span className="block font-medium">Backblaze Personal Backup</span>
            <span className="block text-xs text-muted">{[...(backblaze.this_computer === false ? [t("backblaze.from", { computer: backblaze.computer })] : []), t("added.drives", { count: backblaze.drives }), t("backblaze.what")].join(" · ")}</span></span>
        </label>
      )}
      {folders.map(({ path }) => (
        <div key={path} className="flex items-start gap-3 p-3" data-testid="connect-folder">
          <span className="min-w-0 flex-1"><span className="block truncate font-medium" title={path}>{path}</span><span className="block text-xs text-muted">{storageName("filesystem")} · {t("found.needsPassword")}</span></span>
          <Button onClick={() => found.ask(path)}>{t("found.connect")}</Button>
        </div>
      ))}
      {connections.map((c) => <Connection key={c.config_file} c={c} picked={found.picked.includes(c.config_file)} onToggle={() => found.toggle(c.config_file)} />)}
    </div>
  );
}

function BackblazeElsewhere() {
  const { t } = useTranslation("connect");
  const [open, setOpen] = useState(false);
  const [path, setPath] = useState("");
  const use = useMutation({ mutationFn: () => api.post("/api/setup/backblaze/folder", { path: path.trim() }), onSuccess: (found) => queryClient.setQueryData(foundBackblazeQuery.queryKey, found) });
  if (!open) return <button type="button" className="tap text-xs text-link hover:underline" onClick={() => setOpen(true)}>{t("backblaze.elsewhere")}</button>;
  return (
    <Section title={t("backblaze.elsewhereTitle")}>
      <Note>{t("backblaze.elsewhereNote")}</Note>
      <form className="flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (path.trim()) use.mutate(); }}>
        <Field label={t("backblaze.folder")} className="min-w-64 flex-1"><Input value={path} spellCheck={false} placeholder={t("backblaze.folderHint", { example: "\\\\OTHER-PC\\bzdata" })} onChange={(e) => setPath(e.target.value)} /></Field>
        <Button type="submit" className="h-[2.125rem]" disabled={!path.trim() || use.isPending}>{t(use.isPending ? "checking" : "backblaze.use")}</Button>
      </form>
      {use.error && <p className="text-xs break-words text-warn">{use.error.message}</p>}
    </Section>
  );
}

/** Backblaze is here but can't be read, or may be on another computer. */
export function BackblazeMissing() {
  const { t } = useTranslation("connect");
  const { data, refetch, isFetching } = useQuery(foundBackblazeQuery);
  if (!data || data.added) return null;
  if (!data.blocked) return data.found ? null : <BackblazeElsewhere />;
  return (
    <Section title="Backblaze Personal Backup">
      <p className="text-xs">{data.host_mac ? t("backblaze.blockedMac") : t("backblaze.blocked", { path: data.blocked_path })}</p>
      <div><Button disabled={isFetching} onClick={() => void refetch()}>{t(isFetching ? "checking" : "backblaze.again")}</Button></div>
    </Section>
  );
}
