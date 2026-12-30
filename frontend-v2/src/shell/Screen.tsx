import type { Place } from "@/address/places";
import { Foundation } from "@/dev/Foundation";

import { Churn } from "@/screens/churn/Churn";
import { Dashboard } from "@/screens/dashboard/Dashboard";
import { Excluded } from "@/screens/excluded/Excluded";
import { Logs } from "@/screens/logs/Logs";

import { Overview } from "@/screens/overview/Overview";
import { Policies } from "@/screens/policies/Policies";
import { Repository } from "@/screens/repository/Repository";
import { Search } from "@/screens/search/Search";
import { Snapshots } from "@/screens/snapshots/Snapshots";
import { Tasks } from "@/screens/tasks/Tasks";
import { Tree } from "@/screens/tree/Tree";
import { later } from "@/ui/later";
import { NEEDS_INDEX, OnceBackedUp } from "./NothingYet";

const NewBackup = later(() => import("@/screens/newbackup/NewBackup").then((m) => ({ default: m.NewBackup })));
const Tools = later(() => import("@/screens/tools/Tools").then((m) => ({ default: m.Tools })));
const Backblaze = later(() => import("@/screens/backblaze/Backblaze").then((m) => ({ default: m.Backblaze })));

/** The screen of a tab. */
export function Screen({ place }: { place: Place }) {
  const { repo, tab } = place;
  return repo !== "bz" && NEEDS_INDEX.has(tab) ? <OnceBackedUp repo={repo}><Content place={place} /></OnceBackedUp> : <Content place={place} />;
}

function Content({ place: { repo, tab } }: { place: Place }) {
  if (tab === "dashboard") return <Overview repo={repo} />;
  if (repo === "bz") return <Backblaze repo={repo} tab={tab} />;
  if (tab === "new-backup") return <NewBackup key={repo} repo={repo} />;
  if (tab === "sources") return <Dashboard repo={repo} />;
  if (tab === "snapshots") return <Snapshots key={repo} repo={repo} />;
  if (tab === "tree") return <Tree key={repo} repo={repo} />;
  if (tab === "search") return <Search key={repo} repo={repo} />;
  if (tab === "churn") return <Churn key={repo} repo={repo} />;
  if (tab === "excluded") return <Excluded key={repo} repo={repo} />;
  if (tab === "tools") return <Tools key={repo} repo={repo} />;
  if (tab === "tasks") return <Tasks key={repo} repo={repo} />;
  if (tab === "logs") return <Logs key={repo} repo={repo} />;
  if (tab === "repository") return <Repository key={repo} repo={repo} />;
  if (tab === "policies" && repo !== "bz") return <Policies key={repo} repo={repo} />;
  return <Foundation open={repo} />;
}
