import type { BackupPlace } from "./places";

const WEEK = 7;

/** Its drive's letter. `null`: the place isn't on one. */
export const letterOf = ({ where }: BackupPlace): string | null => (where && /^[a-z]:/i.test(where) ? where.slice(0, 2).toUpperCase() : null);

/** Which disk it is on: a drive's letter, or the whole path elsewhere. */
const diskOf = (place: BackupPlace): string => letterOf(place) ?? `${place.where ?? ""}${place.disk?.size ?? ""}`;

/** Days until the disk is full if everything on it goes on like this week; null where that can't be said, or it isn't growing. */
export function daysLeft(place: BackupPlace, places: readonly BackupPlace[]): number | null {
  if (!place.disk) return null;
  const together = places.filter((p) => p.disk && diskOf(p) === diskOf(place));
  if (together.some((p) => p.growth === undefined)) return null;
  const perDay = together.reduce((sum, p) => sum + (p.growth ?? 0), 0) / WEEK;
  return perDay > 0 ? place.disk.free / perDay : null;
}

/** With less room than this, or for fewer days, somebody should do something about it. */
const LITTLE = 0.05;
const SOON = 14;

export interface FullDisk {
  place: BackupPlace;
  free: number;
  /** Left at the pace of the last week, where that is soon. */
  days: number | null;
}

/** Disks with backups that are nearly full, each once. */
export function fullDisks(places: readonly BackupPlace[]): FullDisk[] {
  const own = places.filter((p) => p.disk && !p.demo && p.away === null);
  const once = own.filter((p, i) => own.findIndex((other) => diskOf(other) === diskOf(p)) === i);
  return once.flatMap((place) => {
    const days = daysLeft(place, own);
    const isSoon = days !== null && days <= SOON;
    return place.disk && (isSoon || place.disk.free < place.disk.size * LITTLE) ? [{ place, free: place.disk.free, days: isSoon ? days : null }] : [];
  });
}
/** Dismissed until only half as much room is left. */
export const fullName = ({ place, free }: FullDisk): string => `full|${diskOf(place)}|${Math.floor(Math.log2(Math.max(1, free)))}`;
