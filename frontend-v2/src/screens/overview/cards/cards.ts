import type { ComponentType } from "react";
import type { Recovery } from "@/data/recovery";
import type { CardDefault } from "../board/arrange";
import type { Drives as DrivesFacts } from "../facts/drives";
import type { BackupPlace } from "../facts/places";
import type { Run } from "../facts/runs";
import { BackedUpLately, MostNew } from "./Backblaze";
import { Drives } from "./Drives";
import { Folders } from "./Folders";
import { Growth } from "./Growth";
import { Health } from "./Health";
import { Places } from "./Places";
import { Ready } from "./Ready";
import { Recent } from "./Recent";
import { Risk } from "./Risk";
import { Space } from "./Space";
import { Today } from "./Today";

/** What every card gets. A card that needs another fact gets it here, not from a request of its own. */
export interface CardProps {
  /** The ones the page counts: without sample data, once there is something of the user's own. */
  places: readonly BackupPlace[];
  all: readonly BackupPlace[];
  /** By repository, newest first; a repository is missing while its list still loads. */
  runs: ReadonlyMap<string, readonly Run[]>;
  /** Late folders whose alert was dismissed (`lateKey`). */
  known: ReadonlySet<string>;
  drives: DrivesFacts;
  recovery: Recovery | undefined;
  /** The repository to open what is about this computer in, such as Excluded: a kopia one, or Backblaze. `null`: there is none. */
  home: string | null;
  /** There is only Backblaze, and no kopia repository. */
  isAlone: boolean;
  now: number;
}

type CardId = "places" | "drives" | "folders" | "today" | "recent" | "health" | "risk" | "ready" | "growth" | "space" | "bzdays" | "bznew";

/** Every card there is, in the order it comes. A new one is its component, a line here and its title in the texts. `about`: "backblaze" for those who have nothing else. */
export const CARDS: readonly (CardDefault & { id: CardId; about: "both" | "kopia" | "backblaze"; Body: ComponentType<CardProps> })[] = [
  { id: "places", about: "both", shown: true, wide: true, Body: Places },
  { id: "drives", about: "both", shown: true, wide: true, Body: Drives },
  { id: "folders", about: "kopia", shown: true, wide: true, Body: Folders },
  { id: "today", about: "kopia", shown: true, wide: true, Body: Today },
  { id: "recent", about: "kopia", shown: true, wide: false, Body: Recent },
  { id: "health", about: "kopia", shown: true, wide: false, Body: Health },
  { id: "risk", about: "kopia", shown: true, wide: false, Body: Risk },
  { id: "ready", about: "kopia", shown: true, wide: false, Body: Ready },
  { id: "growth", about: "kopia", shown: true, wide: false, Body: Growth },
  { id: "space", about: "kopia", shown: true, wide: false, Body: Space },
  { id: "bzdays", about: "backblaze", shown: true, wide: false, Body: BackedUpLately },
  { id: "bznew", about: "backblaze", shown: true, wide: false, Body: MostNew },
];
