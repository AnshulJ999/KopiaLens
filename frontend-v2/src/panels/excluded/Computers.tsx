import { CheckCircle, CircleNotch } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { editComputer, helpersQuery, newCode, type OtherComputer, reloadExcluded, removeComputer } from "@/data/drives";
import { useNow } from "@/look/now";
import * as format from "@/format/format";
import { computersQuery } from "@/panels/settings/data";
import { openSettings } from "@/panels/settings/openSettings";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Section } from "@/ui/panel/parts";
import { Callout, Field, Input, Note } from "@/ui/parts";

const LOOK = 2000;
const isLocal = ["localhost", "127.0.0.1", "[::1]", "tauri.localhost"].includes(location.hostname);

function Close({ name }: { name: string }) {
  const close = useClosePanel();
  return <Button onClick={close}>{name}</Button>;
}

/** A code for one more computer, and what to do with it there. Says so as soon as that computer has joined. */
function AddComputer({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation(["drives", "common"]);
  const code = useMutation({ mutationFn: newCode });
  const { mutate: ask1 } = code;
  useEffect(() => ask1(), [ask1]);
  const { data } = useQuery({ ...helpersQuery, refetchInterval: LOOK, staleTime: 0 });
  const [before, setBefore] = useState<readonly string[] | null>(null);
  if (data && before === null) setBefore(data.computers.filter((c) => c.joined).map((c) => c.id));
  const added = before && data?.computers.find((c) => c.joined && !before.includes(c.id));
  useEffect(() => { if (added) void reloadExcluded(); }, [added]);
  const now = useNow(1000);
  const isOver = !!code.data && code.data.until * 1000 < now;
  const address = isLocal ? code.data?.address ?? null : location.origin;
  const command = `klens helper join ${address ?? "<address>"} ${code.data?.code ?? "…"}`;
  return (
    <Panel id="add-computer" size="question" title={t("drives:addComputer.title")} onClose={onClose} footer={{ end: <Close name={t(added ? "drives:addComputer.done" : "common:close")} /> }}>
      <div className="space-y-4 p-4">
        <Note>{t("drives:addComputer.lead")}</Note>
        {added
          ? <p data-testid="computer-added" className="flex items-center gap-2 text-sm"><CheckCircle size={18} weight="fill" className="text-ok" />{t("drives:addComputer.added", { name: added.name })}</p>
          : (
            <>
              {code.error && <Callout danger role="alert">{code.error.message}</Callout>}
              {code.data && !code.data.reachable && <Callout className="flex flex-wrap items-center gap-2"><span className="min-w-48 flex-1">{t("drives:addComputer.unreachable")}</span><Button onClick={() => openSettings("remote")}>{t("drives:addComputer.openRemote")}</Button></Callout>}
              <div className="rounded-md border border-bd bg-surface2 p-3 text-center">
                <p className="text-xs text-muted">{t("drives:addComputer.code")}</p>
                <p data-testid="computer-code" translate="no" className="font-mono text-2xl font-semibold tracking-wider">{isOver ? "—" : code.data?.code ?? "…"}</p>
                {isOver
                  ? <p className="mt-1 flex items-center justify-center gap-2 text-xs text-warn">{t("drives:addComputer.over")}<Button className="h-6" onClick={() => code.mutate()}>{t("drives:addComputer.newCode")}</Button></p>
                  : code.data && <Note>{t("drives:addComputer.good", { time: format.clock(new Date(code.data.until * 1000)) })}</Note>}
              </div>
              <Section title={t("drives:addComputer.app")}>
                <p className="text-xs">{t("drives:addComputer.appSteps")}</p>
                <p className="text-xs"><span className="text-muted">{t("drives:addComputer.address")}: </span>{address ? <code translate="no" className="select-all">{address}</code> : t("drives:addComputer.addressHere")}</p>
              </Section>
              <Section title={t("drives:addComputer.command")} actions={<Button look="quiet" className="h-5.5" disabled={!code.data} onClick={() => copyText(command)}>{t("common:copyCommand")}</Button>}>
                <pre translate="no" className="rounded-md border border-bd bg-term px-2.5 py-2 font-mono text-(length:--fs-xs) break-all whitespace-pre-wrap text-term-fg">{command}</pre>
              </Section>
              <Note className="flex items-center gap-2"><CircleNotch size={14} className="animate-spin" />{t("drives:addComputer.waiting")}</Note>
            </>
          )}
      </div>
    </Panel>
  );
}

function EditComputer({ computer, onClose }: { computer: OtherComputer; onClose: () => void }) {
  const { t } = useTranslation(["drives", "common"]);
  const [name, setName] = useState(computer.name);
  const [host, setHost] = useState(computer.host);
  const { data: hosts = [] } = useQuery(computersQuery);
  const save = useMutation({ mutationFn: () => editComputer(computer.id, { name: name.trim(), host: host.trim() }), onSuccess: onClose });
  const part = async (lists: boolean) => {
    const how = lists ? "remove" : "disconnect";
    if (!await ask({ title: t(`drives:editComputer.${how}Title`, { name: computer.name }), body: t(`drives:editComputer.${how}Body`), confirm: t(`drives:editComputer.${how}`), danger: true })) return;
    await removeComputer(computer.id, lists).then(onClose, notifyFailure);
  };
  return (
    <Panel id="edit-computer" size="question" title={t("drives:editComputer.title", { name: computer.name })} onClose={onClose}
      footer={{
        start: <>{computer.joined && <Button onClick={() => void part(false)}>{t("drives:editComputer.disconnect")}</Button>}<Button look="danger-line" onClick={() => void part(true)}>{t("drives:editComputer.remove")}</Button></>,
        end: <><Close name={t("common:cancel")} /><Button look="primary" type="submit" form="edit-computer" disabled={!name.trim() || save.isPending}>{t("drives:editComputer.save")}</Button></>,
      }}>
      <form id="edit-computer" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (name.trim()) save.mutate(); }}>
        <Field label={t("drives:editComputer.name")}><Input value={name} maxLength={80} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label={t("drives:editComputer.host")}><Input value={host} list="backup-computers" maxLength={80} spellCheck={false} onChange={(e) => setHost(e.target.value)} /></Field>
        <datalist id="backup-computers">{hosts.map((h) => <option key={h} value={h}>{h}</option>)}</datalist>
        <Note>{t("drives:editComputer.hostNote")}</Note>
        {save.error && <Callout danger role="alert">{save.error.message}</Callout>}
      </form>
    </Panel>
  );
}

export const showAddComputer = (): void => showPanel((close) => <AddComputer onClose={close} />);
export const showEditComputer = (computer: OtherComputer): void => showPanel((close) => <EditComputer computer={computer} onClose={close} />);
