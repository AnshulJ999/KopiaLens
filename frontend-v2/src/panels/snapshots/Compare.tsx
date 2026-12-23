import { queryOptions, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { PickedSnapshot } from "@/actions/snapshots";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";

const compareQuery = (repo: string, older: string, newer: string) => queryOptions({
  queryKey: repoKey("snapshots", repo, "compare", older, newer),
  queryFn: ({ signal }) => api.get("/api/snapshots/diff", { query: { repo, id1: older, id2: newer, run: true }, signal }),
  staleTime: Infinity,
});

function Buttons({ command }: { command: string | undefined }) {
  const { t } = useTranslation("common");
  const close = useClosePanel();
  return <><Button look="quiet" disabled={!command} onClick={() => copyText(command ?? "")}>{t("copyCommand")}</Button><Button onClick={close}>{t("close")}</Button></>;
}

function Compare({ older, newer, onClose }: { older: PickedSnapshot; newer: PickedSnapshot; onClose: () => void }) {
  const { t } = useTranslation("snapshots");
  const { data, error } = useQuery(compareQuery(older.repo, older.id, newer.id));
  return (
    <Panel id="compare-snapshots" size="large" title={t("actions.compare")} subtitle={t("compare.range", { from: format.moment(older.start_time), to: format.moment(newer.start_time) })} onClose={onClose} footer={{ end: <Buttons command={data?.command} /> }}>
      <pre translate="no" data-testid="compare-output" aria-busy={!data && !error} className="m-4 max-h-[70vh] min-h-24 overflow-auto rounded-md border border-bd bg-term px-2.5 py-2 font-mono text-(length:--fs-xs) leading-relaxed break-all whitespace-pre-wrap text-term-fg">
        {error ? error.message : data ? data.output?.trim() || t("compare.same") : t("compare.running")}
      </pre>
    </Panel>
  );
}

/** What changed from the older of two snapshots to the newer one, in kopia's own words. */
export function showCompare(rows: readonly PickedSnapshot[]): void {
  const [older, newer] = rows.toSorted((a, b) => a.start_time.localeCompare(b.start_time));
  if (older && newer) showPanel((close) => <Compare older={older} newer={newer} onClose={close} />);
}
