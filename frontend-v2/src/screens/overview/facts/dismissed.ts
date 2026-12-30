import { maintenanceName, useDismissed } from "@/data/dismissed";
import { markSeen } from "@/data/jobs";
import { fullName } from "./disks";
import type { Trouble } from "./troubles";

/**
 * A name for each thing an alert is about. A folder that was backed up since and is late again is
 * news, and so is another error; a pause without an end comes back the next day, since nothing is
 * backed up meanwhile.
 */
function namesOf(trouble: Trouble, now: number): string[] {
  switch (trouble.kind) {
    // The next time it goes is news
    case "gone": return [`gone|${trouble.drive.id}|${trouble.since}`];
    case "engine": return [`engine|${trouble.place.id}|${trouble.place.engine?.state ?? ""}|${trouble.place.engine?.error ?? ""}`];
    case "late": return trouble.rows.map((r) => `late|${trouble.place.id}|${r.source}|${r.last_time ?? ""}`);
    case "job": return [`job|${trouble.job.job_id}`];
    case "index": case "backblaze": return [`${trouble.kind}|${trouble.place.id}|${trouble.error}`];
    // Kopia words the same problem a little differently each time. Once it was reached again, it is news.
    case "away": return [`away|${trouble.place.id}|${trouble.place.last ?? ""}`];
    case "behind": return [`behind|${trouble.place.id}|${trouble.last ?? ""}`];
    case "full": return [fullName(trouble)];
    case "maintenance": return [maintenanceName(trouble.place.id, trouble.last)];
    case "paused": return [`paused|${trouble.until ?? new Date(now).toDateString()}`];
  }
}

export interface Alerts {
  /** What was dismissed isn't known yet. */
  isLoading: boolean;
  open: readonly Trouble[];
  dismissed: readonly Trouble[];
  dismiss: (trouble: Trouble) => void;
  bringBack: (trouble: Trouble) => void;
}

/** The alerts without those that were dismissed. Dismissing one counts on every device. */
export function useAlerts(troubles: readonly Trouble[], now: number): Alerts {
  const { isLoading, isDismissed: isGone, dismiss, bringBack } = useDismissed();
  const open: Trouble[] = [];
  const dismissed: Trouble[] = [];
  for (const trouble of troubles) {
    if (trouble.kind !== "late") {
      (namesOf(trouble, now).every(isGone) ? dismissed : open).push(trouble);
      continue;
    }
    // Some of the folders in one alert can be new.
    const gone = trouble.rows.filter((row) => namesOf({ ...trouble, rows: [row] }, now).every(isGone));
    const rest = trouble.rows.filter((row) => !gone.includes(row));
    if (rest.length) open.push({ ...trouble, rows: rest });
    if (gone.length) dismissed.push({ ...trouble, rows: gone });
  }
  return {
    isLoading, open, dismissed,
    dismiss: (trouble) => {
      dismiss(namesOf(trouble, now));
      // The header shows it as well, until someone has looked.
      if (trouble.kind === "job") markSeen(trouble.job.job_id);
    },
    bringBack: (trouble) => bringBack(namesOf(trouble, now)),
  };
}
