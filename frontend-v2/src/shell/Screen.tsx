import type { Place } from "@/address/places";
import { Foundation } from "@/dev/Foundation";
import { Dashboard } from "@/screens/dashboard/Dashboard";

/** The screen of a tab. */
export function Screen({ place: { repo, tab } }: { place: Place }) {
  if (tab === "dashboard" && repo !== "bz") return <Dashboard repo={repo} />;
  return <Foundation open={repo} />;
}
