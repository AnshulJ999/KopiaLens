/** Answers that concern the whole app, not the view that happened to ask. */
export type ApiEvent =
  /** The index is encrypted and locked: one unlock box, no error per view. */
  | { type: "locked" }
  /** Setup is closed on a server install: it asks for the setup code. */
  | { type: "setup-code" }
  /** kopia couldn't list a repository: one notice at the top of the page. */
  | { type: "listing-failed"; repo: string; name: string; reason: string }
  /** The server refused a Pro feature, so the licence state on screen is out of date. */
  | { type: "licence-refused" };

type Listener = (event: ApiEvent) => void;
const listeners = new Set<Listener>();

export function onApiEvent(listener: Listener): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export function emitApiEvent(event: ApiEvent): void {
  for (const listener of listeners) listener(event);
}
