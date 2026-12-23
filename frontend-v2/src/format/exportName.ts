import { nameOf } from "./paths";

const slug = (text: string, limit = 0): string => {
  const s = text.toLowerCase().replace(/[^a-z0-9._-]+/g, "-").replace(/[-._]*-[-._]*/g, "-").replace(/^[-._]+|[-._]+$/g, "");
  if (!limit || s.length <= limit) return s;
  const cut = s.lastIndexOf("-", limit);
  return (cut >= limit / 2 ? s.slice(0, cut) : s.slice(0, limit)).replace(/[-._]+$/, "");
};

/**
 * The name of a downloaded file: what it is, what it is about, the repository and the time. The
 * server names its own downloads the same way (core/exportname.py): change both.
 */
export function exportName(what: string, { about = "", repo = "", ext = "csv" }: { about?: string; repo?: string; ext?: string } = {}): string {
  const now = new Date();
  const two = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}`;
  const last = about.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? ""; // never a whole path
  const more = /-and-\d+-more$/.exec(last);
  const head = slug(more ? last.slice(0, more.index) : last, 24);
  const stem = ["kopialens", slug(what), head + (more && head ? more[0] : ""), slug(repo, 16)].filter(Boolean).join("-")
    .slice(0, 100 - stamp.length - ext.length - 2).replace(/[-._]+$/, "");
  return `${stem}-${stamp}.${ext}`;
}

/** What an export of several things is about: the first one's name, and how many more. */
export function aboutOf(paths: readonly string[]): string {
  const [first] = paths;
  if (first === undefined) return "";
  return (nameOf(first) || first) + (paths.length > 1 ? `-and-${paths.length - 1}-more` : "");
}
