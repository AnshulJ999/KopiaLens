import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useVolumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import { Table } from "@/ui/table/Table";
import { ViewError } from "@/ui/ViewError";
import { countsTable } from "./drives";
import { Left } from "./Left";
import { Page } from "./parts";
import { healthQuery } from "./queries";

const NOTES = { windows: "https://www.backblaze.com/computer-backup/docs/backup-client-release-notes-windows", mac: "https://www.backblaze.com/computer-backup/docs/backup-client-release-notes-mac" };
const LOOKS_FOR = ["emptyDrive", "unfinishedScan", "manyRemoved", "forgotten"] as const;

export function Health({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const { data, error, refetch } = useTabQuery(healthQuery(repo));
  const spec = useMemo(() => countsTable(volumes), [volumes]);
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : null;
  const { ok, issues, notices, left, version, drives } = data;
  const verdict = !ok ? t("health.issues", { count: issues.length, n: format.count(issues.length) }) : t(notices.length || left.some((l) => !l.is_moved) ? "health.okWithNotes" : "health.ok");
  return (
    <Page>
      <div data-testid="bz-verdict" className={cn("shrink-0 rounded border p-3 text-sm", ok ? "border-ok-bd" : "border-danger-bd bg-danger-bg")}>
        <h2 className="flex items-center gap-1.5 font-medium">{verdict}
          <Help>{t("health.looksFor")}<ul className="mt-1 list-disc pl-4">{LOOKS_FOR.map((id) => <li key={id}>{t(`health.checks.${id}`)}</li>)}</ul></Help>
        </h2>
        {issues.length > 0 && <ul className="mt-1 list-disc pl-4 text-xs text-danger">{issues.map((issue) => <li key={issue}>{issue}</li>)}</ul>}
      </div>
      {left.map((one) => <Left key={one.day} repo={repo} of={one} />)}
      {notices.length > 0 && <ul className="flex shrink-0 flex-col gap-1 rounded border border-bd-soft p-2 text-sm" data-testid="bz-notices">{notices.map((n) => <li key={n.id}>{n.text}</li>)}</ul>}
      {version.installed && (
        <p data-testid="bz-version" className={cn("flex shrink-0 flex-wrap items-center gap-x-2 rounded border p-2 text-sm", version.outdated ? "border-warn-bd bg-warn-bg" : "border-bd-soft text-muted")}>
          {version.outdated ? (
            <>{t("health.outdated", { installed: version.installed, newest: version.newest })}
              <a href={NOTES[version.platform]} target="_blank" rel="noopener" className="text-link underline underline-offset-2">{t("health.releaseNotes")}</a></>
          ) : version.newest ? t("health.upToDate", { installed: version.installed }) : t("health.version", { installed: version.installed })}
        </p>
      )}
      <div className="flex min-h-[14rem] flex-1 flex-col phone:min-h-0 phone:flex-none"><Table spec={spec} rows={drives} may={may} /></div>
    </Page>
  );
}
