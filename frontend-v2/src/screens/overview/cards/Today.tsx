import { CheckCircle, Clock, Warning } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { folderOf } from "@/data/owners";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import type { BackupPlace } from "../facts/places";
import { DAY, dayStart, type Run } from "../facts/runs";
import type { CardProps } from "./cards";

type Kind = "ran" | "missed" | "planned";
interface Mark { kind: Kind; at: number; folders: readonly string[] }

/** Marks closer than this stand as one, so each can be seen and pointed at. */
const STEP = 20 * 60_000;

/** What one place did today and will still do, by time. */
function marksOf({ sources = [], late, engine }: BackupPlace, runs: readonly Run[], now: number): Mark[] {
  const from = dayStart(now);
  const until = dayStart(now, -1);
  const time = (value: string) => format.toDate(value).getTime();
  const all = [
    ...runs.map(({ at, source }) => ({ kind: "ran" as const, at, source })),
    ...late.flatMap((r) => (r.missed_at ? [{ kind: "missed" as const, at: time(r.missed_at), source: r.source }] : [])),
    ...(engine?.state === "paused" ? [] : sources).flatMap((r) => (r.next_snapshot && !r.overdue && time(r.next_snapshot) > now ? [{ kind: "planned" as const, at: time(r.next_snapshot), source: r.source }] : [])),
  ].filter(({ at }) => at >= from && at < until);
  const marks = new Map<string, Mark & { folders: string[] }>();
  for (const { kind, at, source } of all) {
    const slot = from + Math.floor((at - from) / STEP) * STEP;
    const mark = marks.get(`${kind}${slot}`);
    if (!mark) marks.set(`${kind}${slot}`, { kind, at, folders: [folderOf(source)] });
    else mark.folders.push(folderOf(source));
  }
  return [...marks.values()].toSorted((a, b) => a.at - b.at);
}

const LOOK: Record<Kind, string> = {
  ran: "bg-ok-solid/80",
  missed: "bg-danger-solid",
  planned: "border-[1.5px] border-muted/70",
};
const HOURS = [0, 6, 12, 18];

function useMarkWords() {
  const { t } = useTranslation("overview");
  return ({ kind, at, folders }: Mark): string => {
    const when = format.clock(new Date(at));
    const what = folders.length === 1 ? folders[0] ?? "" : t("folders", { count: folders.length });
    return t(`today.${kind}`, { when, what });
  };
}

/** The day as one line for each place, with what ran, what didn't, and what is still to come. */
function Lanes({ rows, now }: { rows: readonly { place: BackupPlace; marks: readonly Mark[] | null }[]; now: number }) {
  const { t } = useTranslation("overview");
  const label = useRepoLabel();
  const words = useMarkWords();
  const from = dayStart(now);
  const at = (time: number) => `${Math.min(100, (time - from) / DAY * 100)}%`;
  const kinds = (["ran", "missed", "planned"] as const).filter((k) => rows.some((r) => r.marks?.some((m) => m.kind === k)));
  return (
    <div className="space-y-2">
      <div className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 text-xs">
        {rows.map(({ place, marks }) => (
          <div key={place.id} className="contents">
            <span className="flex h-7 max-w-28 items-center text-muted"><span className="truncate" translate="no" title={place.name}>{label(place.id)}</span></span>
            <div className="relative h-7 border-b border-bd-soft">
              {marks ? (
                <ul aria-label={place.name}>
                  {marks.map((m) => (
                    <li key={`${m.kind}${m.at}`} title={words(m)} style={{ left: at(m.at) }} className="absolute top-0.5 -ml-1.5 h-6 w-3 py-1">
                      <span className="sr-only">{words(m)}</span><span aria-hidden className={cn("mx-auto block h-4 w-1.5 rounded-[2px]", LOOK[m.kind])} />
                    </li>
                  ))}
                </ul>
              ) : <span className="kl-late absolute inset-0 flex items-center text-muted">{t("today.reading")}</span>}
              <span aria-hidden style={{ left: at(now) }} className="absolute -inset-y-px w-px bg-fg" />
            </div>
          </div>
        ))}
        <span />
        <span aria-hidden className="relative h-5 text-(length:--fs-xs) text-muted tabular-nums">
          {HOURS.map((h) => <span key={h} style={{ left: `${h / 24 * 100}%` }} className="absolute top-1">{format.clock(new Date(from + h * 3_600_000))}</span>)}
        </span>
      </div>
      <p className="flex flex-wrap gap-x-4 gap-y-1 text-(length:--fs-xs) text-muted">
        {kinds.map((k) => <span key={k} className="flex items-center gap-1.5"><span className={cn("h-3 w-1.5 rounded-[2px]", LOOK[k])} />{t(`today.key.${k}`)}</span>)}
      </p>
    </div>
  );
}

const ICON = { ran: CheckCircle, missed: Warning, planned: Clock } as const;
const TONE = { ran: "text-ok", missed: "text-danger", planned: "text-muted" } as const;
const BEFORE = 5;
const AHEAD = 3;

/** The same as a list: the last few that ran, and the next ones. */
function List({ rows, now }: { rows: readonly { place: BackupPlace; marks: readonly Mark[] | null }[]; now: number }) {
  const { t } = useTranslation("overview");
  const label = useRepoLabel();
  const all = rows.flatMap(({ place, marks }) => (marks ?? []).map((m) => ({ ...m, repo: place.id }))).toSorted((a, b) => a.at - b.at);
  const shown = [...all.filter((m) => m.at <= now).slice(-BEFORE), ...all.filter((m) => m.at > now).slice(0, AHEAD)];
  return (
    <ul>
      {shown.map((m) => {
        const Icon = ICON[m.kind];
        return (
          <li key={`${m.repo}${m.kind}${m.at}`} className="flex items-center gap-2.5 border-b border-bd-soft py-1.5 text-xs last:border-b-0">
            <span className="w-16 shrink-0 whitespace-nowrap text-muted tabular-nums">{format.clock(new Date(m.at))}</span>
            <Icon size={14} aria-label={t(`today.key.${m.kind}`)} className={cn("shrink-0", TONE[m.kind])} />
            <span className="min-w-0 flex-1 truncate" title={m.folders.join("\n")} translate="no">{m.folders.length === 1 ? m.folders[0] : t("folders", { count: m.folders.length })}</span>
            <span className="shrink-0 text-muted" translate="no">{label(m.repo)}</span>
          </li>
        );
      })}
    </ul>
  );
}

export function Today({ places, runs, now }: CardProps) {
  const { t } = useTranslation("overview");
  const as = useDesign<"lanes" | "list">("dashtoday", "lanes");
  const rows = places.filter((p) => p.kind === "kopia" && (p.sources?.length || p.isNew) && !p.demo).map((place) => {
    const known = runs.get(place.id);
    return { place, marks: known ? marksOf(place, known, now) : null };
  });
  if (rows.every(({ marks }) => marks?.length === 0)) return <Note>{t("today.none")}</Note>;
  if (as === "list" && rows.every(({ marks }) => !marks)) return <Note className="kl-late">{t("today.reading")}</Note>;
  return as === "list" ? <List rows={rows} now={now} /> : <Lanes rows={rows} now={now} />;
}
