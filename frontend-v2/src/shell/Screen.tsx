import type { Place } from "@/address/places";
import { Foundation } from "@/dev/Foundation";
import { Dashboard } from "@/screens/dashboard/Dashboard";
import { Policies } from "@/screens/policies/Policies";
import { Search } from "@/screens/search/Search";
import { Tree } from "@/screens/tree/Tree";

/** The screen of a tab. */
export function Screen({ place: { repo, tab } }: { place: Place }) {
  if (tab === "dashboard" && repo !== "bz") return <Dashboard repo={repo} />;
  if (tab === "tree" && repo !== "bz") return <Tree key={repo} repo={repo} />;
  if (tab === "search" && repo !== "bz") return <Search key={repo} repo={repo} />;
  if (tab === "policies" && repo !== "bz") return <Policies key={repo} repo={repo} />;
  return <Foundation open={repo} />;
}
