import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { LogView } from "@/ui/LogView";
import { Pill, Section } from "@/ui/panel/parts";
import { Note, Segments } from "@/ui/parts";
import { proAllows, ProMark } from "@/ui/pro";
import type { DeleteJob, DryRun } from "./useDryRun";

const TELLING = /will remove file|would delete|processing snapshot|replaced manifest|fixed .* snapshots|unchanged|error|unable|warn|fail/i;
const DRAWN = 300;

/** What kopia would do, as it says it. */
function Result({ dry: { job, running, error, stop } }: { dry: DryRun }) {
  const { t } = useTranslation("remove");
  const [mode, setMode] = useState<"clean" | "raw">("clean");
  if (!job && !running && !error) return null;
  const all = job?.lines ?? [];
  const kept = mode === "raw" ? all : all.filter((line) => TELLING.test(line));
  const { snapshots, final_line: last } = job?.summary ?? {};
  const over = job && !running;
  const took = over ? [snapshots !== undefined && t("snapshots", { count: snapshots }), format.duration(job.elapsed)].filter(Boolean).join(" · ") : undefined;
  const cut = kept.length > DRAWN || !!job?.skipped || !!job?.early;
  return (
    <Section title={t(running ? "dry.running" : "dry.result")} count={took} data-testid="dry-result"
      actions={running ? job && <Button look="danger" className="h-5.5" onClick={stop}>{t("dry.stop")}</Button>
        : over && <Segments label={t("dry.output")} value={mode} onChoose={setMode} choices={[{ id: "clean", label: t("dry.clean") }, { id: "raw", label: t("dry.raw") }]} />}>
      {(running || all.length > 0) && <LogView lines={kept.slice(-DRAWN)} empty={t("dry.waiting")} className="max-h-33" />}
      {over && (last || snapshots !== undefined) && <Note>{last ? t("dry.said", { line: last }) : t("dry.would", { count: snapshots ?? 0 })}</Note>}
      {cut && <Note>{job?.log_path ? t("dry.cutLog", { path: job.log_path }) : t("dry.cut")}</Note>}
      {error && <p role="alert" className="text-(length:--fs-xs) text-danger">{error}</p>}
    </Section>
  );
}

interface Props {
  dry: DryRun;
  repo: string;
  /** What would run; null while there is nothing to try. */
  job: DeleteJob | null;
  feature?: string;
  /** The delete is only a part of what this window does. */
  part?: boolean;
  /** The kopia commands. Empty without Pro, where the button says what Pro is. */
  command?: string;
  /** What "Show command" shows, where that is more than what is copied. */
  shown?: string;
  /** Why it can't run yet. */
  note?: ReactNode;
  children?: ReactNode;
}

/** The bar above a delete's footer: try it first, and the commands behind it. */
export function DryRunBar({ dry, repo, job, feature, part, command, shown = command, note, children }: Props) {
  const { t } = useTranslation(["remove", "common"]);
  const [open, setOpen] = useState(false);
  const mark = <ProMark feature={feature} repo={repo} />;
  const allowed = () => !feature || proAllows(feature, repo);
  return (
    <>
      <div className="flex flex-wrap items-center gap-2 rounded-md border border-bd bg-surface2 p-2.5" data-testid="run-bar">
        <Button data-testid="dry-run" disabled={dry.running || !job} onClick={() => { if (job && allowed()) dry.start(job); }}>{t(dry.job && !dry.running ? "dry.again" : part ? "dry.runDelete" : "dry.run")} {mark}</Button>
        {dry.checked && <Pill tone="ok">{t("dry.checked")}</Pill>}
        <span className="flex-1" />
        {note && <Note>{note}</Note>}
        {command !== undefined && <Button look="quiet" disabled={!job} onClick={() => { if (allowed()) copyText(command); }}>{t("common:copyCommand")} {mark}</Button>}
        {children}
        {command && <Button look="quiet" onClick={() => setOpen(!open)}>{t(open ? "command.hide" : "command.show")}</Button>}
      </div>
      {command && open && <pre translate="no" className="max-h-36 overflow-auto rounded-md border border-bd bg-term px-2.5 py-2 font-mono text-(length:--fs-xs) leading-relaxed break-all whitespace-pre-wrap text-term-fg">{shown}</pre>}
      <Result dry={dry} />
    </>
  );
}
