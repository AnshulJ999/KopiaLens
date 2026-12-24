import type { ComponentType } from "react";
import type { CardDefault } from "../board/arrange";
import type { BackupPlace } from "../facts/places";
import type { Run } from "../facts/runs";
import { Places } from "./Places";
import { Recent } from "./Recent";
import { Space } from "./Space";
import { Today } from "./Today";

/** What every card gets. A card that needs another fact gets it here, not from a request of its own. */
export interface CardProps {
  places: readonly BackupPlace[];
  /** By repository, newest first; a repository is missing while its list still loads. */
  runs: ReadonlyMap<string, readonly Run[]>;
  now: number;
}

type CardId = "places" | "today" | "recent" | "space";

/** Every card there is, in the order it comes. A new one is its component, a line here and its title in the texts. */
export const CARDS: readonly (CardDefault & { id: CardId; Body: ComponentType<CardProps> })[] = [
  { id: "places", shown: true, wide: true, Body: Places },
  { id: "today", shown: true, wide: true, Body: Today },
  { id: "recent", shown: true, wide: false, Body: Recent },
  { id: "space", shown: true, wide: false, Body: Space },
];
