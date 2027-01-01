import type { Question } from "@/ui/confirm/confirm";
import type { PolicyWrite, Shape } from "./data";

/** Rules that have been worked out: what the panel's buttons and "Exclude & delete" need of them. */
export interface Exclusion {
  repo: string;
  /** What is excluded, each with a backup that has it. */
  items: readonly { path: string; folder: boolean; source: string | null }[];
  writes: readonly PolicyWrite[];
  /** Every rule was checked against the index. */
  ready: boolean;
  loading: boolean;
  /** Every backup leaves it out already, so there is no rule to add. */
  already: boolean;
  /** Sources that still back it up afterwards. */
  still: readonly string[];
  shape: Shape;
  /** The user set something up here, as opposed to what was suggested. */
  edited: boolean;
  /** What the job is called in the job list. */
  label: string;
  /** Rules are still being worked out or checked. */
  checking: boolean;
  /** Enter was pressed in a typed rule: it goes on like the button as soon as the rule is checked. */
  goesOn: boolean;
  wentOn: () => void;
  question: () => Question;
}
