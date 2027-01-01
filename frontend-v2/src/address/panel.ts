import { useRouterState } from "@tanstack/react-router";
import { router } from "./router";
import { searchValues, type Value } from "./views";

/** A file or folder whose panel is open. It is part of the address, so Back closes it and a refresh keeps it. */
export interface OpenThing {
  kind: "file" | "folder";
  path: string;
  /** The backup it is looked at in; none for a folder in all of them. */
  source: string | null;
}

declare module "@tanstack/react-router" {
  interface HistoryState {
    /** The panels this one was opened from, the first one first. There is a step back to each. */
    trail?: OpenThing[];
  }
}

const read = (search: Record<string, unknown>): OpenThing | null => {
  const { panel, path, in: source } = searchValues(search);
  if ((panel !== "file" && panel !== "folder") || path === undefined) return null;
  return { kind: panel, path: String(path), source: source === undefined ? null : String(source) };
};

/** The open file or folder, and the ones on the way to it. */
export function useOpenThing(): { thing: OpenThing | null; trail: OpenThing[] } {
  const text = useRouterState({ select: (s) => JSON.stringify({ thing: read(s.location.search), trail: s.location.state.trail ?? [] }) });
  return JSON.parse(text) as { thing: OpenThing | null; trail: OpenThing[] };
}

const here = () => {
  const { search, pathname, state } = router.state.location;
  const { panel: _panel, path: _path, in: _in, ...view } = searchValues(search);
  return { to: pathname, view, thing: read(search), trail: state.trail };
};

/** Opens a file's or folder's panel, over the one that is open. */
export function openThing({ kind, path, source }: OpenThing): void {
  const { to, view, thing, trail } = here();
  const search: Record<string, Value> = { ...view, panel: kind, path, ...(source && { in: source }) };
  void router.navigate({ to, search, state: { trail: thing && trail ? [...trail, thing] : [] } });
}

/** Back to a panel on the way here: 0 is the first one that was opened. */
export function backTo(step: number): void {
  const { trail } = here();
  if (trail) router.history.go(step - trail.length);
}

/** Closes the open panel, if there is one, and with it the ones it was opened from. */
export function closeThing(): void {
  const { to, view, thing, trail } = here();
  if (!thing) return;
  // Opened here, so the page as it was is that many steps back. From an address, there is none.
  if (trail) router.history.go(-trail.length - 1);
  else void router.navigate({ to, search: view, replace: true });
}
