import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { useTabOpen } from "@/shell/tabOpen";
import { cn } from "@/ui/cn";
import { Loading } from "@/ui/Loading";
import { Note } from "@/ui/parts";
import { ViewError } from "@/ui/ViewError";
import { appLogQuery } from "./data";

const isError = (level: string) => level === "ERROR" || level === "CRITICAL";
const isWarning = (level: string) => level === "WARNING" || level === "WARN";

/** What KopiaLens wrote about itself. It stays a log: lines of any length, newest first. */
export function AppLog({ file, level, small }: { file: string; level: string; small: boolean }) {
  const { t } = useTranslation("logs");
  const { data, error, refetch } = useQuery({ ...appLogQuery(file, level), enabled: useTabOpen() });
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : <Loading />;
  return (
    <>
      <ol translate="no" data-testid="app-log" className={cn("min-h-0 flex-1 overflow-auto rounded-lg border border-bd bg-surface font-mono", small ? "text-[0.6875rem]" : "text-xs")}>
        {data.records.map((r, i) => (
          // The list is read anew as a whole, and two lines can be the same.
          // oxlint-disable-next-line react/no-array-index-key
          <li key={i} className="flex gap-x-2 border-b border-bd-soft px-2 py-0.5 last:border-b-0 even:bg-surface2 phone:flex-wrap">
            <span className="shrink-0 whitespace-nowrap text-muted not-phone:w-38">{r.ts === null ? "" : format.stamp(r.ts)}</span>
            <span className={cn("shrink-0 font-medium not-phone:w-18", isError(r.level) ? "text-danger" : isWarning(r.level) ? "text-warn" : "text-muted")}>{r.level}</span>
            <span className="shrink-0 truncate text-muted not-phone:w-36" title={r.logger}>{r.logger.replace(/^kopialens\./, "")}</span>
            <span className={cn("min-w-0 flex-1 break-all whitespace-pre-wrap phone:basis-full", isError(r.level) && "text-danger")}>{r.message}</span>
          </li>
        ))}
        {!data.records.length && <li className="p-3 font-sans text-xs text-muted">{t("app.empty")}</li>}
      </ol>
      {data.truncated && <Note className="shrink-0 break-all">{t("app.cut", { path: data.path })}</Note>}
    </>
  );
}
