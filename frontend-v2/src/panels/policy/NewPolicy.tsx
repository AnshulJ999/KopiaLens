import { useState } from "react";
import { useTranslation } from "react-i18next";
import { hostQuery } from "@/data/host";
import { ownerOf } from "@/data/owners";
import { fieldsQuery, overviewQuery } from "@/data/policies";
import { useTabQuery } from "@/data/tabQuery";
import { Button } from "@/ui/Button";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Field, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { addCreated } from "./drafts";
import { fullFolder } from "./targets";

function Buttons({ onOpen }: { onOpen: () => boolean }) {
  const { t } = useTranslation(["policy", "common"]);
  const close = useClosePanel();
  return <><Button onClick={close}>{t("common:cancel")}</Button><Button look="primary" data-testid="new-policy-open" onClick={() => { if (onOpen()) close(); }}>{t("create.open")}</Button></>;
}

function NewPolicy({ repo, onOpen, onClose }: { repo: string; onOpen: (target: string) => void; onClose: () => void }) {
  const { t } = useTranslation(["policy", "folders", "sources"]);
  const { data: overview } = useTabQuery(overviewQuery(repo));
  const { data: client } = useTabQuery({ ...fieldsQuery(repo), select: (m) => m.client });
  const { data: windows } = useTabQuery({ ...hostQuery, select: (h) => h.os === "windows" });
  const owners = [...new Set(overview?.sources.map((s) => ownerOf(s.source)))];
  const mine = client?.user && client.host ? `${client.user}@${client.host}` : owners[0] ?? "";
  const [chosen, setChosen] = useState<string | null>(null);
  const [path, setPath] = useState("");
  const [isWrong, setIsWrong] = useState(false);
  const owner = chosen ?? (owners.length && !owners.includes(mine) ? owners[0] ?? mine : mine);
  const open = (): boolean => {
    const folder = fullFolder(path);
    setIsWrong(!folder);
    if (!folder || !owner) return false;
    const target = `${owner}:${folder}`;
    const isKnown = overview?.sources.some((s) => s.source === target) || overview?.others.some((o) => o.target === target);
    if (!isKnown) addCreated(repo, target);
    onOpen(target);
    return true;
  };
  return (
    <Panel id="new-policy" size="medium" title={t("create.title")} onClose={onClose} footer={{ end: <Buttons onOpen={open} /> }}>
      <div className="space-y-3 p-4">
        <div className="flex items-end gap-2">
          <Field label={t("create.folder")} className="flex-1"><Input value={path} onChange={(e) => setPath(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && open()) onClose(); }} placeholder={t(windows ? "create.hintWindows" : "create.hint")} spellCheck={false} data-testid="new-policy-path" className="font-mono" /></Field>
          <Button className="h-[2.125rem] font-medium phone:h-10" onClick={() => void pickFolder(path).then((folder) => { if (folder) setPath(folder); })}>{t("folders:browse")}</Button>
        </div>
        <Field label={t("create.owner")}>
          <select value={owner} onChange={(e) => setChosen(e.target.value)} className="h-[2.125rem] rounded-md border border-bd bg-surface2 px-2 text-xs font-normal phone:h-10">{(owners.length ? owners : [mine]).map((o) => <option key={o}>{o}</option>)}</select>
        </Field>
        <Note>{t("create.note")}</Note>
        {isWrong && <Callout role="alert">{t("create.wrong")}</Callout>}
      </div>
    </Panel>
  );
}

/** Starts a policy for a folder that has none, and opens it in the editor. */
export const showNewPolicy = (repo: string, onOpen: (target: string) => void): void => showPanel((close) => <NewPolicy repo={repo} onOpen={onOpen} onClose={close} />);
