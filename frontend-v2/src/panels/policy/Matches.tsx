import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useSourceName } from "@/data/owners";
import { matchesQuery } from "@/data/policies";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { nameOf, parentOf, separatorOf } from "@/format/paths";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { List, ListRow } from "@/ui/panel/parts";
import { Callout, Note, Segments } from "@/ui/parts";

interface Asked { repo: string; target: string; pattern: string; mode: "disk" | "index"; rules: readonly string[] }

function Matches({ repo, target, pattern, mode: first, rules, onClose }: Asked & { onClose: () => void }) {
  const { t } = useTranslation("policy");
  const sourceName = useSourceName(repo);
  const [mode, setMode] = useState(first);
  const [chosen, setChosen] = useState<string | null>(null);
  const { data, error, isPending } = useTabQuery(matchesQuery(repo, { target, pattern, mode, source: chosen, rules: mode === "disk" && rules.length ? rules : null }));
  const byFolder = Object.entries(Object.groupBy(data?.items ?? [], (m) => parentOf(m.path) ?? m.path)).map(([folder, items = []]) => ({ folder, items, bytes: items.reduce((sum, m) => sum + (m.size ?? 0), 0) })).toSorted((a, b) => b.bytes - a.bytes);
  const note = error?.message ?? data?.error ?? data?.note;
  return (
    <Panel id="rule-matches" size="large" title={<>{t("matches.title")}<span translate="no" className="truncate font-mono text-xs font-normal">{pattern}</span></>} onClose={onClose}
      top={(
        <div className="flex flex-wrap items-center gap-2 border-b border-bd px-4 py-2">
          <Segments label={t("matches.where")} value={mode} onChoose={setMode} choices={[{ id: "disk", label: t("matches.disk") }, { id: "index", label: t("matches.index") }]} />
          {data && data.scope.length > 1 && (
            <select value={chosen ?? data.source ?? ""} onChange={(e) => setChosen(e.target.value)} aria-label={t("matches.source")} className="h-(--ctl-h) max-w-120 min-w-0 rounded-md border border-bd bg-surface2 px-2 text-xs">
              {data.scope.map((s) => <option key={s} value={s}>{sourceName(s)}</option>)}
            </select>
          )}
          <Note className="flex-[1_0_16rem]">{t(mode === "disk" ? "matches.diskNote" : "matches.indexNote")}</Note>
        </div>
      )}>
      <div className="space-y-3 p-4">
        {isPending && <Note aria-live="polite">{t("matches.looking")}</Note>}
        {data && (
          <p className="flex flex-wrap gap-3 text-xs">
            <span className="font-medium" data-field="matches">{t("matches.found", { count: data.total, shown: format.count(data.total), size: format.size(data.bytes) })}</span>
            {data.capped && <span className="text-muted">{t("matches.biggest", { shown: format.count(data.items.length) })}</span>}{data.provider && <span className="text-muted">{t(data.provider === "everything" ? "matches.everything" : "matches.scan")}</span>}
          </p>
        )}
        {note && <Callout>{note}</Callout>}
        {byFolder.map(({ folder, items, bytes }) => (
          <div key={folder}>
            <p className="mb-1 flex gap-2 text-xs font-medium"><span translate="no" className="min-w-0 flex-1 font-mono break-all">{folder}</span><span className="text-muted tabular-nums">{format.size(bytes)}</span></p>
            <List whole>{items.map((m) => <ListRow key={m.path}><span translate="no" className="min-w-0 flex-1 font-mono break-all">{nameOf(m.path)}{m.is_dir && separatorOf(m.path)}</span><span className="text-muted tabular-nums">{m.size === null ? t("matches.notMeasured") : format.size(m.size)}</span></ListRow>)}</List>
          </div>
        ))}
        {data && !data.items.length && !note && <Note>{t("matches.none")}</Note>}
      </div>
    </Panel>
  );
}

/** The files a rule leaves out: those on disk, or the backed-up ones it would drop. */
export const showMatches = (asked: Asked): void => showPanel((close) => <Matches {...asked} onClose={close} />);
