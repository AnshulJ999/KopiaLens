import { useEffect, useEffectEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appKey } from "@/data/areas";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { notifyFailure } from "@/ui/notice";
import { Bar, Callout, Field, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { useKeptLayout } from "@/ui/table/layouts";
import { CheckResult, ToolHead } from "./parts";

/** How the last check went, for the page of all tools. `at` in seconds since 1970. */
export interface LastCheck { version: 1; at: number; same: number; wrong: number }
export const LAST_CHECK = "last-restore-check";

const AGAIN = 1000;
const wrongOf = (r: { different?: { files: number }; missing?: { files: number }; unreadable?: { files: number } }) => (r.different?.files ?? 0) + (r.missing?.files ?? 0) + (r.unreadable?.files ?? 0);

function Folder({ label, value, onChange, testId }: { label: string; value: string; onChange: (path: string) => void; testId: string }) {
  const { t } = useTranslation("folders");
  return (
    <div className="flex items-end gap-2">
      <Field label={label} className="min-w-0 flex-1"><Input value={value} data-testid={testId} spellCheck={false} className="font-mono" onChange={(e) => onChange(e.target.value)} /></Field>
      <Button className="h-[2.125rem] phone:h-10" onClick={() => void pickFolder(value).then((path) => { if (path) onChange(path); })}>{t("browse")}</Button>
    </div>
  );
}

/** Compares a restored folder with the one it came from, file by file, as that was when its drive was listed last. */
export function CheckRestore({ repo }: { repo: string }) {
  const { t } = useTranslation(["tools", "common"]);
  const [path, setPath] = useState("");
  const [restored, setRestored] = useState("");
  const [id, setId] = useState<number | null>(null);
  const [refused, setRefused] = useState("");
  const [, keep] = useKeptLayout<LastCheck>(LAST_CHECK);
  const { data } = useTabQuery({
    queryKey: appKey("drive-check", id), enabled: id !== null, queryFn: ({ signal }) => api.get("/api/drives/check", { query: { id: id ?? 0 }, signal }),
    refetchInterval: ({ state }) => (state.data?.result ? false : AGAIN),
  });
  const result = data?.result ?? null;
  const isRunning = id !== null && !result;
  const remember = useEffectEvent(() => { if (result && !result.error && !result.stopped) keep(() => ({ version: 1, at: Math.floor(Date.now() / 1000), same: (result.same ?? 0) + (result.unproven?.files ?? 0), wrong: wrongOf(result) })); });
  useEffect(() => { if (result) remember(); }, [result]);
  const change = (set: (path: string) => void) => (next: string) => { set(next); setId(null); setRefused(""); };
  const start = () => {
    setRefused("");
    api.post("/api/drives/check", { path: path.trim(), restored: restored.trim() }).then((begun) => setId(begun.id), (error: Error) => setRefused(error.message));
  };
  const stop = () => { if (id !== null) api.post("/api/drives/stop", { id }).catch(notifyFailure); };
  return (
    <div className="h-full overflow-auto" data-testid="tool-page-check">
      <div className="mx-auto max-w-3xl space-y-4 pb-4">
        <ToolHead repo={repo} title={t("tools:check.name")} about={t("tools:check.intro")} />
        <section className="kl-card space-y-3 rounded-lg border border-bd bg-surface p-4">
          <Folder label={t("tools:check.from")} value={path} onChange={change(setPath)} testId="check-from" />
          <Folder label={t("tools:check.restored")} value={restored} onChange={change(setRestored)} testId="check-restored" />
          {refused && <Callout danger role="alert">{refused}</Callout>}
          <div className="flex items-center gap-3">
            <Button look="primary" data-testid="check-start" disabled={!path.trim() || !restored.trim() || isRunning} onClick={start}>{t("tools:check.start")}</Button>
            {isRunning && <><span className="w-40"><Bar label={t("tools:check.running")} value={null} /></span><Note aria-live="polite">{t("tools:check.sofar", { count: data?.files ?? 0, shown: format.count(data?.files ?? 0) })}</Note><Button look="quiet" onClick={stop}>{t("tools:stop")}</Button></>}
          </div>
        </section>
        {result && <section className="kl-card rounded-lg border border-bd bg-surface p-4"><CheckResult of={result} /></section>}
      </div>
    </div>
  );
}
