import * as format from "@/format/format";
import { say } from "@/text/text";
import type { Pill, Value } from "./columns";

const LEAST = 1_000_000;

/** What more comes back when the identical copies of a folder's files elsewhere go too. Nothing for a trifle. */
export function copiesAdd(alone: Value<number>, withCopies: Value<number>): readonly Pill[] {
  if (typeof alone !== "number" || typeof withCopies !== "number") return [];
  const more = withCopies - alone;
  if (more < LEAST || more < withCopies / 100) return [];
  const values = { size: format.size(more) };
  return [{ label: say({ key: "files:withCopies", values }), tone: "neutral", tip: say({ key: "files:withCopiesTip", values }) }];
}
