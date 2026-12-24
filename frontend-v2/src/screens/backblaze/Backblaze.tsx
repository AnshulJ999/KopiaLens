import { useMutation } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { type BzStatus, bzStatusQuery, isReading, readAgain } from "@/data/backblaze";
import { useTabQuery } from "@/data/tabQuery";
import { Button } from "@/ui/Button";
import { Loading } from "@/ui/Loading";
import { notifyFailure } from "@/ui/notice";
import { Bar } from "@/ui/parts";
import { ViewError } from "@/ui/ViewError";
import { Churn } from "./Churn";
import { Dashboard } from "./Dashboard";
import { Excluded } from "./Excluded";
import { Exclusions } from "./Exclusions";
import { Health } from "./Health";
import { Queue } from "./Queue";
import { Search } from "./Search";
import { Sessions } from "./Sessions";
import { Tree } from "./Tree";

const SCREENS: Record<string, (props: { repo: string }) => ReactNode> = {
  dashboard: Dashboard, search: Search, tree: Tree, excluded: Excluded, exclusions: Exclusions, churn: Churn, queue: Queue, sessions: Sessions, health: Health,
};

const Instead = ({ title, id, children }: { title: string; id: string; children: ReactNode }) => (
  <div data-testid={id} className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center">
    <h2 className="text-base font-medium">{title}</h2>{children}
  </div>
);

/** How far the reading is: by the size of Backblaze's lists, which is known before it starts. */
function Reading({ status: { building, progress, folder_change_pending: newFolder } }: { status: BzStatus }) {
  const { t } = useTranslation("backblaze");
  const share = progress?.share ?? null;
  const known = share !== null && share < 1;
  const doing = !building ? t("reading.queued") : share === null ? t("reading.starting")
    : progress?.drive ? t("reading.drive", { drive: progress.drive, at: progress.at ?? 1, of: progress.of ?? 1 }) : t("reading.finishing");
  return (
    <Instead id="bz-reading" title={t("reading.title")}>
      <div className="my-1 flex w-[26rem] max-w-full flex-col gap-2 text-sm">
        <Bar value={known ? share * 100 : null} label={t("reading.title")} />
        <p className="flex tabular-nums"><span>{doing}</span>{known && <span className="ml-auto text-muted">{Math.round(share * 100)}%</span>}</p>
      </div>
      <p className="max-w-lg text-sm whitespace-pre-line text-muted">{t(newFolder ? "reading.newFolder" : "reading.note")}</p>
    </Instead>
  );
}

function NotIndexed({ repo, error }: { repo: string; error: string | null }) {
  const { t } = useTranslation("backblaze");
  const start = useMutation({ mutationFn: () => readAgain(repo), onError: notifyFailure });
  return (
    <Instead id="bz-not-indexed" title={t("notIndexed.title")}>
      <p className={`max-w-lg text-sm ${error ? "text-danger" : "text-muted"}`}>{error ? t("notIndexed.failed", { reason: error }) : t("notIndexed.note")}</p>
      <Button look="primary" className="mt-2" disabled={start.isPending} onClick={() => start.mutate()}>{t("index.button")}</Button>
    </Instead>
  );
}

/** A Backblaze tab, or what stands in its place while there is nothing to show. A later reading leaves the pages alone. */
export function Backblaze({ repo, tab }: { repo: string; tab: string }) {
  const { t } = useTranslation("backblaze");
  const { data: status, error, refetch } = useTabQuery(bzStatusQuery(repo));
  if (!status) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : <Loading />;
  if (status.folder_change_pending || (!status.built && isReading(status))) return <Reading status={status} />;
  if (!status.built && status.waiting_for_scan) {
    return (
      <Instead id="bz-waiting" title={status.computer ? t("waiting.titleOn", { computer: status.computer }) : t("waiting.title")}>
        <p className="max-w-lg text-sm text-muted">{t("waiting.note")}</p>
      </Instead>
    );
  }
  if (!status.built && status.available) return <NotIndexed repo={repo} error={status.last_error} />;
  const Tab = SCREENS[tab] ?? Dashboard;
  return <Tab repo={repo} />;
}
