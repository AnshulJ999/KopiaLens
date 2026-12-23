import { ArrowClockwise } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { type BzStatus, bzStatusQuery, isReading, readAgain, reloadBackblaze, useReadResult } from "@/data/backblaze";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { notifyFailure } from "@/ui/notice";
import { IconButton } from "./HeaderButtons";

const LINE = "inline-flex h-8 shrink-0 items-center gap-1.5 rounded border px-2 text-xs whitespace-nowrap";

/** Whether the backup is done: what Backblaze still has to upload, by its own count. */
function useLine() {
  const { t } = useTranslation("backblaze");
  return (s: BzStatus): string => {
    if (isReading(s)) {
      const share = s.progress?.share;
      return typeof share === "number" && share < 1 ? t("line.readingShare", { percent: Math.round(share * 100) }) : t("line.reading");
    }
    if (!s.built) return t(s.waiting_for_scan ? "line.waiting" : "line.notIndexed");
    const { remaining_files: files, remaining_bytes: bytes } = s.remaining ?? {};
    if (files === undefined && bytes === undefined) return t("line.unknown");
    if (!Number(files) && !Number(bytes)) return t("line.nothingLeft");
    return t("line.toUpload", { size: format.size(Number(bytes ?? 0)), count: Number(files ?? 0), n: format.count(Number(files ?? 0)) });
  };
}

function useTip() {
  const { t } = useTranslation("backblaze");
  return ({ built, backed_files = 0, total_files = 0, last_check_ts, last_scan }: BzStatus): string => [
    ...(built ? [t("line.backed", { n: format.count(backed_files) }), t("line.onDisk", { n: format.count(total_files) })] : []),
    ...(last_check_ts ? [t("line.checked", { when: format.ago(last_check_ts) })] : []),
    ...(last_scan ? [t("line.scanned", { when: format.ago(last_scan) })] : []),
  ].join(" · ");
}

export function BackblazeLine({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const { data } = useQuery(bzStatusQuery(repo));
  const result = useReadResult();
  const line = useLine();
  const tip = useTip();
  if (!data) return null;
  const busy = isReading(data);
  const failed = result.at !== null && result.error ? t("result.failed", { reason: result.error }) : undefined;
  return (
    <span className="flex shrink-0 items-center gap-2">
      {!busy && result.at !== null && (
        <span title={failed} data-testid="bz-result"
          className={cn(LINE, "border-transparent", failed ? "bg-danger-bg text-danger" : "bg-ok-bg text-ok")}>
          <span className="max-w-80 truncate">{failed ?? t("result.done", { when: format.moment(result.at) })}</span>
        </span>
      )}
      <span title={tip(data)} data-testid="bz-line" className={cn(LINE, "tabular-nums", busy ? "border-warn-bd bg-warn-bg text-warn" : "border-bd bg-surface2")}>
        {busy && <span className="size-2 animate-pulse rounded-full bg-warn" />}{line(data)}
      </span>
    </span>
  );
}

export function BackblazeIndexButton({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const { data } = useQuery(bzStatusQuery(repo));
  const start = useMutation({ mutationFn: () => readAgain(repo), onError: notifyFailure });
  return (
    <button type="button" disabled={!data || data.building || start.isPending} onClick={() => start.mutate()} title={t("index.tip")} data-testid="index-button"
      className="tap flex h-8 shrink-0 items-center gap-1.5 rounded bg-primary px-3 text-xs font-medium whitespace-nowrap text-primary-fg disabled:opacity-50">
      <ArrowClockwise size={14} />{t("index.button")}
    </button>
  );
}

export function BackblazeRefreshButton({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const refresh = useMutation({ mutationFn: () => reloadBackblaze(repo), onError: notifyFailure });
  return <IconButton icon={ArrowClockwise} label={t("refresh")} spin={refresh.isPending} disabled={refresh.isPending} onClick={() => refresh.mutate()} />;
}
