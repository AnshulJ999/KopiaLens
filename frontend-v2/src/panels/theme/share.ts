import { type OwnTheme, ownFrom } from "@/look/appearance";
import { type Paint, PLAIN } from "@/look/paint";

/** A theme as one line of text, to send to somebody. It starts with what it is, so that it can stand in a message. */
const START = "kopialens-theme";

type Shared = Omit<OwnTheme, "id" | "swatch">;

export function toText({ name, base, paint }: Shared): string {
  // Only what differs, to keep the line short
  const some = Object.fromEntries((Object.keys(paint) as (keyof Paint)[]).filter((part) => JSON.stringify(paint[part]) !== JSON.stringify(PLAIN[part])).map((part) => [part, paint[part]]));
  const bytes = new TextEncoder().encode(JSON.stringify({ name, base, paint: some }));
  return `${START} ${btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "")}`;
}

/** The theme in a text, or null where there is none. */
export function fromText(text: string): Omit<OwnTheme, "id"> | null {
  const found = new RegExp(`${START}\\s+([\\w-]+)`).exec(text)?.[1];
  if (!found) return null;
  try {
    const bytes = Uint8Array.from(atob(found.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
    const [made] = ownFrom([{ ...JSON.parse(new TextDecoder().decode(bytes)) as object, id: "own-fromtext" }]);
    if (!made) return null;
    const { id: _ours, ...theme } = made;
    return theme;
  } catch {
    return null;
  }
}
