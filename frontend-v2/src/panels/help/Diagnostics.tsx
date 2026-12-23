import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appUrl } from "@/boot";
import { appKey } from "@/data/areas";
import { helpQuery, versionName } from "@/data/help";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { Callout, Check, Chips, Note } from "@/ui/parts";

const PARTS = ["problems", "app_log", "index_logs", "history", "settings", "kopia_status"] as const;
type Part = (typeof PARTS)[number];

/** A new issue on the project's page, with its fields filled in. */
export const issueUrl = (repo: string, version: string, fields: Record<string, string>): string =>
  `${repo.replace(/\/$/, "")}/issues/new?${new URLSearchParams({ template: "bug_report.yml", version, ...fields }).toString()}`;

/** A file for a bug report: what goes in, how it reads, and where to send it. */
function Diagnostics({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation(["diagnostics", "common"]);
  const { data: help } = useQuery(helpQuery);
  const [parts, setParts] = useState<readonly Part[]>(PARTS);
  const [hide, setHide] = useState(true);
  const [days, setDays] = useState(7);
  const [file, setFile] = useState("summary.txt");
  const [mailed, setMailed] = useState(false);
  const asked = { sections: PARTS.filter((p) => parts.includes(p)).join(","), anonymise: hide, days };
  const { data, error, isFetching } = useQuery({
    queryKey: appKey("diagnostics", asked.sections, hide, days),
    queryFn: ({ signal }) => api.get("/api/diagnostics/preview", { query: asked, signal }),
    placeholderData: keepPreviousData, staleTime: 0, retry: false,
  });
  const names = Object.keys(data?.files ?? {});
  const open = names.includes(file) ? file : names[0] ?? "";
  const id = data?.id ?? "";
  const mail = help?.links.support_email ?? "";
  const download = () => window.open(appUrl(`/api/diagnostics/download?${new URLSearchParams({ sections: asked.sections, anonymise: String(hide), days: String(days), id }).toString()}`), "_blank");
  const version = help ? versionName(help.update) : "";
  const email = () => {
    location.href = `mailto:${mail}?subject=${encodeURIComponent(t("diagnostics:mail.subject", { id }))}&body=${encodeURIComponent(t("diagnostics:mail.body", { version, install: help?.install_type ?? "", id }))}`;
    setMailed(true);
  };
  return (
    <Panel id="diagnostics" size="wide" tall title={t("diagnostics:title")} subtitle={id && t("diagnostics:bundle", { id })} onClose={onClose} footer={{
      start: mailed ? <Note>{t("diagnostics:noMail")} <button type="button" className="text-link underline" onClick={() => copyText(mail)}>{mail}</button></Note> : <Note>{t("diagnostics:attach")}</Note>,
      end: <><Button data-testid="diagnostics-download" disabled={!data || isFetching} onClick={download}>{t("diagnostics:download")}</Button><Button disabled={!id || !help?.links.repo} onClick={() => window.open(issueUrl(help?.links.repo ?? "", version, { logs: t("diagnostics:attached", { id }) }), "_blank", "noopener")}>{t("diagnostics:issue")}</Button>{help?.pro && <Button disabled={!id} onClick={email}>{t("diagnostics:email")}</Button>}</>,
    }}>
      <div className="flex h-full phone:flex-col">
        <div className="w-60 shrink-0 space-y-3 overflow-auto border-r border-bd p-4 phone:w-full phone:border-r-0 phone:border-b">
          <div><h3 className="mb-1 text-xs font-medium">{t("diagnostics:always.title")}</h3><Note>{t("diagnostics:always.note")}</Note></div>
          <div className="space-y-1.5">
            <h3 className="text-xs font-medium">{t("diagnostics:also")}</h3>
            {PARTS.map((part) => (
              <div key={part} className="flex items-center gap-2">
                <Check checked={parts.includes(part)} onChange={(e) => setParts((all) => (e.target.checked ? [...all, part] : all.filter((p) => p !== part)))}>{t(`diagnostics:parts.${part}`)}</Check>
                {part === "problems" && <select value={days} disabled={!parts.includes("problems")} aria-label={t("diagnostics:period")} onChange={(e) => setDays(Number(e.target.value))} className="h-6 rounded-md border border-bd bg-surface2 px-1 text-xs">{[1, 7, 30].map((d) => <option key={d} value={d}>{t("diagnostics:days", { count: d })}</option>)}</select>}
              </div>
            ))}
          </div>
          <Check checked={hide} onChange={(e) => setHide(e.target.checked)} className="items-start [&>input]:mt-0.5"><span>{t("diagnostics:anonymise")}<span className="block text-(length:--fs-xs) text-muted">{t("diagnostics:anonymiseNote")}</span></span></Check>
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-2 p-4">
          <Chips label={t("diagnostics:files")} value={open} choices={names.map((name) => ({ id: name, label: name }))} onChoose={setFile} />
          {error && <Callout role="alert">{t("diagnostics:failed", { reason: error.message })}</Callout>}
          <pre translate="no" className={cn("min-h-64 flex-1 overflow-auto rounded-md bg-term p-2 font-mono text-(length:--fs-xs) break-all whitespace-pre-wrap text-term-fg", isFetching && "opacity-60")}>{data ? data.files[open] || t("diagnostics:empty") : t("diagnostics:building")}</pre>
        </div>
      </div>
    </Panel>
  );
}
export const showDiagnostics = (): void => showPanel((close) => <Diagnostics onClose={close} />);
