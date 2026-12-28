import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { allDrives, allWork, type DrivesState, pauseReading, reloadExcluded, stopWork, trustDrive, type Work } from "@/data/drives";
import * as format from "@/format/format";
import { withoutEnd } from "@/format/paths";
import { Banner } from "@/ui/Banner";
import { Button } from "@/ui/Button";
import type { Drives } from "./data";

/** Which drive something goes on for: "C:", or "C: on laptop". */
function useDriveName(state: DrivesState): (id: string) => string {
  const { t } = useTranslation("excluded");
  return (id) => {
    const drive = allDrives(state).find((d) => d.id === id);
    const computer = state.computers.find((c) => c.drives.some((d) => d.id === id));
    const name = drive ? withoutEnd(drive.path) || drive.path : id;
    return computer ? `${name} ${t("on", { computer: computer.name })}` : name;
  };
}

/** What is running now, with a way to stop. */
function WorkLine({ work, name }: { work: Work; name: string }) {
  const { t } = useTranslation(["drives", "files"]);
  const { what, files = 0, before = 0, bytes = 0, of_files: ofFiles = 0, of_bytes: ofBytes = 0, seconds } = work;
  const said = t(`drives:work.${what}`, { drive: name });
  const done = [
    ...(what === "read" && ofFiles ? [t("drives:work.ofFiles", { done: format.count(files), all: format.count(ofFiles) }), t("drives:work.ofBytes", { done: format.size(bytes), all: format.size(ofBytes) })]
      // The list before is only a measure: there can be more files by now
      : before && files ? [t("drives:work.ofFiles", { done: format.count(Math.min(files, before)), all: format.count(before) })]
        : files ? [t("files:count", { count: files, shown: format.count(files) })] : []),
    format.duration(seconds),
  ];
  const isReading = what === "read" && !work.computer;
  return (
    <div data-testid={`work-${what}`} className="flex items-center gap-2">
      <span className="truncate tabular-nums">{[said, ...done].join(" · ")}</span>
      <Button look="quiet" className="h-6 phone:h-9" aria-label={t("drives:work.stopIt", { what: said })} onClick={() => void (isReading ? pauseReading(work.drive, true) : stopWork(work))}>{t(isReading ? "drives:work.pause" : "drives:work.stop")}</Button>
    </div>
  );
}

/** What goes on with the lists, and what somebody has to look at. */
export function ListsStatus({ state, without }: { state: DrivesState; without: Drives["without"] }) {
  const { t } = useTranslation("drives");
  const nameOf = useDriveName(state);
  const work = allWork(state).filter((w) => w.what !== "check");
  // As soon as one is done there is something new to show.
  const running = work.map((w) => `${w.computer?.id ?? ""} ${w.id}`).join();
  const before = useRef(running);
  useEffect(() => {
    if (before.current.split(",").some((id) => id && !running.split(",").includes(id))) void reloadExcluded();
    before.current = running;
  }, [running, before]);
  const all = allDrives(state);
  const namesOf = (part: "index" | "rules") => without.filter((w) => w.part === part).map((w) => w.name ?? w.repo);
  const [noIndex, noRules] = [namesOf("index"), namesOf("rules")];
  const waiting = [...new Set(work.filter((w) => w.state === "waiting").map((w) => nameOf(w.drive)))];
  return (
    <>
      {all.map(({ id, list }) => {
        const doubted = list?.doubted;
        return typeof doubted === "number" && <Banner key={id} data-testid="drive-doubted" title={t("doubted.title", { drive: nameOf(id) })} note={t("doubted.note")}><Button onClick={() => void trustDrive(id, doubted)}>{t("doubted.confirm")}</Button></Banner>;
      })}
      {state.computers.filter((c) => c.locked).map((c) => <p key={c.id} data-testid="computer-locked" className="shrink-0 px-1 text-xs text-warn">{t("lockedComputer", { computer: c.name })}</p>)}
      {work.length > 0 && (
        <div data-testid="lists-work" className="flex shrink-0 flex-wrap items-center gap-x-6 px-1 text-xs text-muted">
          {work.filter((w) => w.state !== "waiting").map((w) => <WorkLine key={`${w.computer?.id ?? ""} ${w.id}`} work={w} name={nameOf(w.drive)} />)}
          {waiting.length > 0 && <span className="leading-6">{t("work.next", { drives: waiting.join(", ") })}</span>}
        </div>
      )}
      {state.options.read_files && all.filter((d) => d.paused && d.on).map((d) => (
        <div key={d.id} className="flex shrink-0 items-center gap-2 px-1 text-xs text-muted"><span>{t("paused", { drive: nameOf(d.id) })}</span><Button look="quiet" onClick={() => void pauseReading(d.id, false)}>{t("goOn")}</Button></div>
      ))}
      {noIndex.length > 0 && <p data-testid="without-index" className="shrink-0 px-1 text-xs text-warn">{t(noIndex.length > 1 ? "without.indexMany" : "without.index", { names: noIndex.join(", ") })}</p>}
      {noRules.length > 0 && <p className="shrink-0 px-1 text-xs text-warn">{t("without.rules", { names: noRules.join(", ") })}</p>}
    </>
  );
}
