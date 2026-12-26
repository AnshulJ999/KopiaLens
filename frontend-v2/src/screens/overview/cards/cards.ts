import type { ComponentType } from "react";
import type { CardDefault } from "../board/arrange";
import type { BackupPlace } from "../facts/places";
import type { Run } from "../facts/runs";
import { Folders } from "./Folders";
import { Growth } from "./Growth";
import { Health } from "./Health";
import { Places } from "./Places";
import { Recent } from "./Recent";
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
  now: number;
}

type CardId = "folders" | "places" | "today" | "recent" | "growth" | "health" | "space";

/** Every card there is, in the order it comes. A new one is its component, a line here and its title in the texts. */
export const CARDS: readonly (CardDefault & { id: CardId; Body: ComponentType<CardProps> })[] = [
  { id: "folders", shown: true, wide: true, Body: Folders },
  { id: "places", shown: true, wide: true, Body: Places },
  { id: "today", shown: true, wide: true, Body: Today },
  { id: "recent", shown: true, wide: false, Body: Recent },
  { id: "health", shown: true, wide: false, Body: Health },
  { id: "growth", shown: true, wide: false, Body: Growth },
  { id: "space", shown: true, wide: false, Body: Space },
];
