import { useView } from "@/address/view";
import { CheckRestore } from "./CheckRestore";
import { CompareBackblaze } from "./CompareBackblaze";
import { TOOLS } from "./data";
import { Recovery } from "./recovery/Recovery";
import { Start } from "./Start";

/** Tools for all backups: a page to start from, and a page for each tool that has no other place. */
export function Tools({ repo }: { repo: string }) {
  const [view, change] = useView(repo, "tools", TOOLS);
  if (view.tool === "recovery") return <Recovery repo={repo} view={view} change={change} />;
  if (view.tool === "check") return <CheckRestore repo={repo} />;
  if (view.tool === "backblaze") return <CompareBackblaze repo={repo} view={view} change={change} />;
  return <Start repo={repo} />;
}
