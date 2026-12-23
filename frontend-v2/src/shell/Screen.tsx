import type { Place } from "@/address/places";
import { Foundation } from "@/dev/Foundation";
import { Backblaze } from "@/screens/backblaze/Backblaze";
import { Dashboard } from "@/screens/dashboard/Dashboard";
import { Policies } from "@/screens/policies/Policies";
import { Search } from "@/screens/search/Search";
import { Tree } from "@/screens/tree/Tree";

/** The screen of a tab. */
export function Screen({ place: { repo, tab } }: { place: Place }) {
  if (repo === "bz") return <Backblaze repo={repo} tab={tab} />;
  if (tab === "dashboard") return <Dashboard repo={repo} />;
  if (tab === "tree") return <Tree key={repo} repo={repo} />;
  if (tab === "search") return <Search key={repo} repo={repo} />;
  if (tab === "policies" && repo !== "bz") return <Policies key={repo} repo={repo} />;
  return <Foundation open={repo} />;
}
