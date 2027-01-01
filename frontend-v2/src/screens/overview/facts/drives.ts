import { allDrives, allWork, drivesStateQuery, driveSumsQuery } from "@/data/drives";
import { useTabQuery } from "@/data/tabQuery";
import { withoutEnd } from "@/format/paths";

type FilesAndBytes = readonly [files: number, bytes: number];
const NONE: FilesAndBytes = [0, 0];

/** A drive with a list, and what its files are to the backups. */
export interface DriveFacts {
  id: string;
  /** The path of its top, and how it is called: "C:". */
  path: string;
  name: string;
  /** The computer it belongs to, when that isn't this one. */
  computer: string | null;
  size: number | null;
  free: number | null;
  kopia: FilesAndBytes;
  /** In no repository, but with Backblaze. */
  backblaze: FilesAndBytes;
  nowhere: FilesAndBytes;
  /** Kopia's own files, where a repository lies on it. */
  repository: FilesAndBytes;
  /** Should be in the last backup and isn't, without what somebody said is fine. */
  missing: FilesAndBytes;
  fresh: FilesAndBytes;
  changed: FilesAndBytes;
}

export interface Drives {
  /** Nobody has chosen drives yet, or this computer has none to choose. */
  is: "loading" | "unavailable" | "unset" | "ready";
  drives: readonly DriveFacts[];
  /** Figures of some drives are still to come. */
  isPartial: boolean;
  hasBackblaze: boolean;
}

export function useDrives(): Drives {
  const { data: state, isError: hasFailed } = useTabQuery(drivesStateQuery);
  const { data } = useTabQuery({ ...driveSumsQuery, enabled: !!state?.set_up });
  if (!state) return { is: hasFailed ? "unavailable" : "loading", drives: [], isPartial: false, hasBackblaze: false };
  if (!state.set_up) return { is: state.available ? "unset" : "unavailable", drives: [], isPartial: false, hasBackblaze: false };
  const listed = allDrives(state).filter((d) => d.on && d.list);
  const known = listed.flatMap((d) => { const sums = data?.drives[d.id]; return sums ? [{ d, sums }] : []; });
  return {
    is: listed.length || allWork(state).length ? "ready" : "unset", isPartial: !data || known.length < listed.length, hasBackblaze: known.some(({ sums }) => sums.has_backblaze),
    drives: known.map(({ d, sums: { states, backblaze, nowhere, aside = NONE } }): DriveFacts => {
      const of = (state: keyof typeof states): FilesAndBytes => states[state] ?? NONE;
      const [backed, changed, missed] = [of("backed"), of("changed"), of("missed")];
      return {
        id: d.id, path: d.path, name: withoutEnd(d.path) || d.path, computer: state.computers.find((c) => c.drives.some((x) => x.id === d.id))?.name ?? null,
        size: d.total, free: d.total !== null && d.used !== null ? d.total - d.used : null,
        kopia: [backed[0] + changed[0], backed[1] + changed[1]], backblaze, nowhere, repository: of("repository"), missing: [missed[0] - aside[0], missed[1] - aside[1]], fresh: of("new"), changed,
      };
    }),
  };
}

/** Files that should be in the last backup and aren't, over all drives. */
export const missingOf = ({ drives }: Drives): FilesAndBytes => drives.reduce<FilesAndBytes>((sum, d) => [sum[0] + d.missing[0], sum[1] + d.missing[1]], NONE);
