import { ArrowLeft } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { allDrives, type DrivesState, saveDrives } from "@/data/drives";
import * as format from "@/format/format";
import { copyIndexNow } from "@/panels/settings/data";
import { storeSetting } from "@/panels/settings/values";
import { Button, IconButton } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { Help } from "@/ui/Help";
import { notify, notifyFailure } from "@/ui/notice";
import { Note } from "@/ui/parts";
import { Copy, EVERY, Latest, type PartProps, Prints, When } from "./Choices";
import { type Changes, copyOf, driveOf, isChanged, losing, optionsOf, setupOf, UNCHANGED } from "./draft";
import { Drives } from "./Drives";

const PARTS = ["drives", "when", "latest", "prints", "copy"] as const;
const BODY: Record<(typeof PARTS)[number], (props: PartProps) => ReactNode> = { drives: Drives, when: When, latest: Latest, prints: Prints, copy: Copy };

function Part({ id, children }: { id: (typeof PARTS)[number]; children: ReactNode }) {
  const { t } = useTranslation("drives");
  return (
    <section data-testid={`part-${id}`} aria-labelledby={`drives-${id}`} className="@container rounded-lg border border-bd bg-surface">
      <h2 id={`drives-${id}`} className="flex items-center gap-2 px-3.5 pt-3 text-sm font-semibold"><span className="kl-pill">{PARTS.indexOf(id) + 1}</span>{t(`part.${id}`)}</h2>
      <div className="px-3.5 pt-2.5 pb-3.5">{children}</div>
    </section>
  );
}

/** What the choices add up to, and the button that begins it. */
function Summary({ state, changes, refused, busy, onSave }: { state: DrivesState; changes: Changes; refused: string; busy: boolean; onSave: () => void }) {
  const { t } = useTranslation("drives");
  const options = optionsOf(state, changes);
  const copy = copyOf(state, changes);
  const chosen = allDrives(state).filter((d) => driveOf(changes, d).on);
  const every = EVERY.find((e) => e === options.every_hours) ?? 24;
  const rows = [
    [t("sum.runs"), t(`when.${every}`)],
    [t("sum.kept"), t("sum.keptOf", { ...options.keep })],
    [t("sum.reads"), t(options.read_files ? "sum.readsYes" : "sum.readsNo")],
    [t("sum.copy"), copy.on && copy.dir ? <span key="copy" translate="no" className="break-all">{copy.dir}</span> : t("sum.copyNone")],
  ] as const;
  const problem = !chosen.length && !state.set_up ? t("sum.nothing") : copy.on && !copy.dir.trim() ? t("copy.missing") : refused;
  return (
    <section data-testid="drives-summary" aria-label={t("sum.label")} className="space-y-3 rounded-lg border border-bd bg-surface p-3.5">
      <div>
        <p className="text-2xl leading-tight font-semibold tabular-nums">{t("sum.drives", { count: chosen.length })}</p>
        <p className="text-xs text-muted tabular-nums">{t("sum.used", { size: format.size(chosen.reduce((sum, d) => sum + (d.used ?? 0), 0)) })}</p>
      </div>
      <dl className="space-y-1.5 text-xs">{rows.map(([name, value]) => <div key={name} className="flex items-baseline gap-3"><dt className="w-20 shrink-0 text-muted">{name}</dt><dd className="min-w-0 flex-1 break-words">{value}</dd></div>)}</dl>
      <Button look="primary" className="h-9 w-full" data-testid="save-drives" disabled={busy || !!problem || (state.set_up && !isChanged(changes))} title={problem || undefined} onClick={onSave}>
        {t(busy ? "saving" : state.set_up ? "save" : "start")}
      </Button>
      {problem ? <Note className="text-warn">{problem}</Note> : !state.set_up && <Note>{t("sum.first")}</Note>}
    </section>
  );
}

/** Which drives have a list, how often it is made, and what of it is kept. Shown once by itself, and later from the toolbar. */
export function Setup({ state, onDone, onLater }: { state: DrivesState; onDone: () => void; /** To the tab without lists, where that shows something. */ onLater: (() => void) | null }) {
  const { t } = useTranslation(["drives", "newbackup"]);
  const [changes, setChanges] = useState<Changes>(UNCHANGED);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState({ dir: "", why: "" });
  const { on: isCopied, dir } = copyOf(state, changes);
  const folder = isCopied ? dir.trim() : "";
  const refused = folder && folder === refusal.dir ? refusal.why : "";
  const change = (next: Partial<Changes>) => setChanges((now) => ({ ...now, ...next }));

  const leave = async () => {
    if (isChanged(changes) && !await ask({ title: t("drives:leave.title"), body: t("drives:leave.body"), confirm: t("drives:leave.confirm") })) return;
    if (state.set_up) onDone(); else onLater?.();
  };
  const save = async () => {
    const lost = losing(state, changes);
    const names = [...lost.groups.map((g) => t(`newbackup:leave.list.${g}.name`)), ...lost.folders];
    if (names.length && !await ask({
      title: t("drives:lose.title"), body: t("drives:lose.body"), facts: [[t("drives:lose.folders"), names.join(", ")]], callout: t("drives:lose.callout"), confirm: t("drives:lose.confirm"), danger: true,
    })) return;
    const isOther = folder !== state.copy.dir;
    setBusy(true);
    // First, so that nothing has begun yet when the folder can't be used
    const why = isOther ? await storeSetting("index_backup_dir", folder).then(() => "", (error: Error) => error.message) : "";
    if (why) {
      setRefusal({ dir: folder, why });
      setBusy(false);
      return;
    }
    try {
      await saveDrives(setupOf(state, changes));
      if (isOther && folder) void copyIndexNow().catch(notifyFailure);
      notify(t(state.set_up ? "drives:saved" : "drives:started"));
      setChanges(UNCHANGED);
      onDone();
    } catch (error) {
      notifyFailure(error);
    } finally {
      setBusy(false);
    }
  };

  const mayLeave = state.set_up || onLater !== null;
  return (
    <div className="h-full overflow-auto" data-testid="drives-setup">
      <div className="@container mx-auto max-w-6xl space-y-3 pb-4">
        <header className="flex items-center gap-2">
          {state.set_up && <IconButton icon={ArrowLeft} label={t("drives:back")} data-testid="setup-back" onClick={() => void leave()} />}
          <h1 className="text-lg font-semibold">{t(state.set_up ? "drives:title.later" : "drives:title.first")}</h1>
          {state.set_up && <Help docs="disk-scanning">{t("drives:lead")}</Help>}
          {!state.set_up && mayLeave && <Button look="quiet" className="ml-auto" data-testid="setup-later" onClick={() => void leave()}>{t("drives:notNow")}</Button>}
        </header>
        {!state.set_up && <p className="max-w-3xl text-sm text-muted">{t("drives:lead")}</p>}
        <div className="grid items-start gap-3 @4xl:grid-cols-[minmax(0,1fr)_19rem]">
          <div className="space-y-3">{PARTS.map((id) => { const Body = BODY[id]; return <Part key={id} id={id}><Body state={state} changes={changes} change={change} refused={refused} /></Part>; })}</div>
          <div className="@4xl:sticky @4xl:top-0"><Summary state={state} changes={changes} refused={refused} busy={busy} onSave={() => void save()} /></div>
        </div>
      </div>
    </div>
  );
}
