import type { DeleteJob, DryRun } from "@/panels/dryRun/useDryRun";
import type { Fact } from "./parts";

/** A delete that has been prepared: what the panels, the dry run and "Exclude & delete" need of it. */
export interface Deletion {
  /** Null until it is known what it takes, or while there is nothing to take. */
  job: DeleteJob | null;
  /** What the job is called in the job list, and its shorter name as one step of another job. */
  label: string;
  name: string;
  /** The first line of the question before it runs: what is deleted. */
  what: Fact;
  facts: readonly Fact[];
  /** What the user may not expect. */
  callout: string;
  /** The backups it takes something from. */
  sources: readonly string[];
  dry: DryRun;
  /** The Pro feature it is part of; none for what everyone can do. */
  feature?: string;
  /** Said under the question, over when the space comes back. */
  note?: string;
  command: string;
  /** The server no longer accepts what was worked out: works it out again. */
  again: () => void;
  /** The delete has begun. */
  started?: () => void;
}
