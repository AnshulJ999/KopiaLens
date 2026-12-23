import { Check as Tick } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appUrl } from "@/boot";
import { helpQuery, versionName } from "@/data/help";
import { queryClient } from "@/data/client";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Check, Field, Note, TextArea } from "@/ui/parts";
import { issueUrl, showDiagnostics } from "./Diagnostics";

type Way = "issue" | "email";
const EVERYTHING = { sections: "problems,app_log,index_logs,history,settings,kopia_status", anonymise: "true", days: "7" };
const TITLE = 80;

/** Saves the diagnostics file the way a click on a download link does. */
async function saveDiagnostics(): Promise<{ id: string; file: string }> {
  const { id, file_name: file } = await api.get("/api/diagnostics/preview", { query: EVERYTHING });
  const link = document.createElement("a");
  link.href = appUrl(`/api/diagnostics/download?${new URLSearchParams({ ...EVERYTHING, id }).toString()}`);
  link.download = file;
  link.click();
  return { id, file };
}

interface Sent { way: Way; file: string; /** The browser stopped the new window: the user opens it. */ blocked: string; mail: string }

function useReport(what: string, expected: string, attach: boolean) {
  const { t } = useTranslation("help");
  return useMutation({
    mutationFn: async (way: Way): Promise<Sent> => {
      if (!what.trim()) throw new Error(t("report.empty"));
      const help = await queryClient.ensureQueryData(helpQuery);
      const { id, file } = attach ? await saveDiagnostics() : { id: "", file: "" };
      const text = what.trim() + (expected.trim() ? `\n\n${t("report.expectedInText")}\n${expected.trim()}` : "");
      const version = versionName(help.update);
      if (way === "email") {
        const mail = help.links.support_email;
        const body = `${text}\n\nKopiaLens ${version}, ${help.install_type}.${id ? ` ${t("report.mailFile", { id })}` : ""}`;
        // In this window: a mail link in a new one leaves an empty tab behind.
        location.href = `mailto:${mail}?subject=${encodeURIComponent(t("report.mailSubject"))}&body=${encodeURIComponent(body)}`;
        return { way, file, blocked: "", mail };
      }
      const url = issueUrl(help.links.repo, version, { title: (what.trim().split("\n")[0] ?? "").slice(0, TITLE), what: text, ...(id && { logs: t("report.issueFile", { id }) }) });
      const opened = window.open(url, "_blank"); // with "noopener" it always returns null
      if (opened) opened.opener = null;
      return { way, file, blocked: opened ? "" : url, mail: "" };
    },
  });
}

/** What happens after the click, ticked off once it has. */
function Steps({ way, attach, sent }: { way: Way; attach: boolean; sent: boolean }) {
  const { t } = useTranslation("help");
  const steps = [...(attach ? [{ text: t("report.steps.saves"), done: sent }] : []), { text: t(`report.steps.${way}`), done: sent }, ...(attach ? [{ text: t(`report.steps.${way}Attach`), done: false }] : [])];
  return (
    <div className="text-xs">
      <p className="mb-1 font-medium">{t("report.how")}</p>
      <ol className="space-y-0.5">
        {steps.map(({ text, done }, i) => (
          <li key={text} className="flex gap-2">
            <span className={cn("grid size-4 shrink-0 place-items-center rounded-full border text-[0.625rem]", done ? "border-ok-bd text-ok" : "border-bd text-muted")}>{done ? <Tick size={10} weight="bold" /> : i + 1}</span>{text}
          </li>
        ))}
      </ol>
    </div>
  );
}

function Done({ sent: { way, file, blocked, mail } }: { sent: Sent }) {
  const { t } = useTranslation(["help", "common"]);
  return (
    <>
      <output className="block rounded-md border border-ok-bd bg-ok-bg px-2.5 py-1.5 text-xs text-ok">
        {file ? `${t("help:report.saved", { file })} ${t(`help:report.${way}Next`)}` : t(`help:report.${way}Opened`)}
        {blocked && <> <a href={blocked} target="_blank" rel="noopener" className="underline underline-offset-2">{t("help:report.openIssue")}</a></>}
      </output>
      {mail && <Note className="flex items-center gap-1.5">{t("help:report.noMail")} <span className="text-fg">{mail}</span><Button className="h-5.5" onClick={() => copyText(mail)}>{t("common:copy")}</Button></Note>}
    </>
  );
}

function Buttons({ report, pro }: { report: ReturnType<typeof useReport>; pro: boolean }) {
  const { t } = useTranslation(["help", "common"]);
  return (
    <>
      <Button onClick={useClosePanel()}>{t(report.data ? "common:close" : "common:cancel")}</Button>
      {pro && <Button disabled={report.isPending} onClick={() => report.mutate("email")}>{t("help:report.email")}</Button>}
      <Button look="primary" data-testid="report-issue" disabled={report.isPending} onClick={() => report.mutate("issue")}>{t(report.isPending ? "help:report.preparing" : "help:report.issue")}</Button>
    </>
  );
}

function Report({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("help");
  const { data: help } = useQuery(helpQuery);
  const [what, setWhat] = useState("");
  const [expected, setExpected] = useState("");
  const [attach, setAttach] = useState(true);
  const report = useReport(what, expected, attach);
  const optional = <span className="font-normal text-muted">{t("optional")}</span>;
  return (
    <Panel id="report" size="question" title={t("report.title")} onClose={onClose} mayClose={(aside) => !aside || !what.trim() || !!report.data} footer={{ end: <Buttons report={report} pro={!!help?.pro} /> }}>
      <div className="space-y-3 p-4">
        <Field label={t("report.what")}><TextArea rows={4} value={what} onChange={(e) => setWhat(e.target.value)} /></Field>
        <Field label={<span>{t("report.expected")} {optional}</span>}><TextArea rows={2} value={expected} onChange={(e) => setExpected(e.target.value)} /></Field>
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <Check checked={attach} onChange={(e) => setAttach(e.target.checked)}>{t("report.attach")} <span className="text-muted">{t("report.hidden")}</span></Check>
          <button type="button" className="tap underline underline-offset-2" onClick={showDiagnostics}>{t("report.preview")}</button>
        </div>
        <Steps way={report.data?.way ?? "issue"} attach={attach} sent={!!report.data} />
        {report.data && <Done sent={report.data} />}
        {report.error && <p role="alert" className="text-xs text-danger">{report.error.message}</p>}
      </div>
    </Panel>
  );
}
export const showReport = (): void => showPanel((close) => <Report onClose={close} />);
