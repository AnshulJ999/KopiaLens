import { Coffee, GithubLogo, Heart, type Icon, PatreonLogo, PaypalLogo } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { appUrl } from "@/boot";
import { helpQuery, versionName } from "@/data/help";
import { showDiagnostics } from "@/panels/help/Diagnostics";
import { showUpdate, useUpdateCheck } from "@/panels/help/Update";
import { showWhatsNew } from "@/panels/help/WhatsNew";
import { copyText } from "@/ui/copy";
import { Note } from "@/ui/parts";
import { SetButton } from "../controls";
import { aboutQuery } from "../data";

const Line = ({ name, children, tip }: { name: string; children: ReactNode; tip?: string | undefined }) => (
  <div className="flex items-center justify-between gap-3"><span className="shrink-0 font-medium">{name}</span><span className="min-w-0 truncate text-right text-xs" title={tip}>{children}</span></div>
);
const ICONS: Readonly<Record<string, Icon>> = { github: GithubLogo, patreon: PatreonLogo, coffee: Coffee, paypal: PaypalLogo };
const SupportIcon = ({ name }: { name: string | undefined }) => { const Shown = ICONS[name ?? ""] ?? Heart; return <Shown size={14} />; };
const systemOf = ({ os, python }: { os: string; python: string }): string => (python ? `${os} · Python ${python}` : os);
const LINK = "inline-flex h-8 items-center gap-1.5 rounded-md border border-bd bg-surface px-3 text-xs hover:bg-hover";

export function About() {
  const { t } = useTranslation(["about", "common"]);
  const { data: about } = useQuery(aboutQuery);
  const { data: help } = useQuery(helpQuery);
  const { check, isChecking } = useUpdateCheck();
  if (!about) return <Note aria-live="polite">{t("common:loading")}</Note>;
  const update = help?.update;
  const beta = update?.beta ? " Beta" : "";
  const commit = about.commit ? ` (${about.commit})` : "";
  const kopia = about.kopia.available ? about.kopia.version || t("about:unknown") : t("about:notFound");
  const runs = t(about.profile === "desktop" ? "about:desktop" : "about:server");
  const details = [
    `KopiaLens ${about.version}${beta}${commit}`, `kopia ${about.kopia.version || "unknown"} (${about.kopia.path || "not found"})`, `Data format ${about.data_format}`,
    `${systemOf(about)}${about.compiled ? " · compiled" : ""}`, `Running as ${about.profile === "desktop" ? "desktop app" : "server"}`, `Data folder ${about.data_dir}`, `HTTPS certificates: ${about.certificates || "unknown"}`,
  ].join("\n");
  const support = (Array.isArray(help?.links.support) ? help.links.support : []) as { url: string; label: string; icon?: string; note?: string }[];
  return (
    <div className="space-y-3">
      <Line name="KopiaLens" tip={about.commit ? t("about:builtFrom", { commit: about.commit }) : undefined}>{about.version}{beta}{commit}</Line>
      <Line name="kopia" tip={about.kopia.path}>{kopia}</Line>
      <Line name={t("about:runningAs")}>{runs}</Line>
      <Line name={t("about:dataFolder")} tip={about.data_dir}>{about.data_dir}</Line>
      <Line name={t("about:dataFormat")}>{about.data_format}</Line>
      <Line name={t("about:system")}>{systemOf(about)}</Line>
      {about.certificates && <Line name={t("about:certificates")} tip={about.certificates}>{about.certificates}</Line>}
      <div className="flex items-center justify-between gap-3"><span className="font-medium">{t("about:updates")}</span>
        <span className="flex items-center gap-2 text-xs">{update?.available ? t(update.skipped ? "about:isSkipped" : "about:isOut", { version: versionName({ version: update.latest ?? "", beta: update.latest_beta }) }) : t(update?.checked_at ? "about:upToDate" : "about:notChecked")}
          <SetButton disabled={isChecking} onClick={() => (update?.available ? showUpdate() : check())}>{t(update?.available ? "about:seeUpdate" : isChecking ? "about:checking" : "about:checkNow")}</SetButton>
          <SetButton onClick={showWhatsNew}>{t("about:whatsNew")}</SetButton></span></div>
      {about.notices && <div className="flex items-center justify-between gap-3"><span className="font-medium">{t("about:notices")}</span><a className={LINK} href={appUrl("/api/app/notices")} download>{t("about:download")}</a></div>}
      {support.length > 0 && (
        <div className="flex items-start justify-between gap-3"><span className="shrink-0 font-medium">{t("about:support")}</span>
          <span className="flex flex-wrap justify-end gap-1.5">{support.map((l) => <a key={l.url} className={LINK} href={l.url} target="_blank" rel="noopener noreferrer"><SupportIcon name={l.icon} />{l.label}{l.note && <span className="text-muted">· {l.note}</span>}</a>)}</span></div>
      )}
      <div className="flex flex-wrap items-center justify-between gap-3"><span className="font-medium">{t("about:forBugs")}</span><span className="flex gap-2"><SetButton onClick={() => copyText(details)}>{t("about:copy")}</SetButton><SetButton onClick={() => showDiagnostics()}>{t("about:bundle")}</SetButton></span></div>
      <Note className="pt-2">{t("about:kopia")}</Note>
    </div>
  );
}
