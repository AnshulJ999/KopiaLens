/** "Getting started" on the Dashboard, kept from the end of a first setup until the user hides it. */
export interface StartList {
  version: 1;
  /** The repository that was made in setup. */
  repo: string;
}
export const START_LIST = "start";
