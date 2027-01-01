import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "@/data/areas";
import { find } from "@/ui/find";

type Pages = Answer<"/api/help/docs", "get">["pages"];

/** A heading with the text under it: what a search finds. */
interface Part {
  page: string;
  /** Empty for what stands above a page's first heading. */
  id: string;
  title: string;
  text: string;
}
export type Docs = Answer<"/api/help/docs", "get"> & { parts: readonly Part[] };

/** The name GitHub gives a heading in an address, so links written for GitHub work here too. */
export const headingId = (text: string): string =>
  text.trim().toLowerCase().replace(/<[^>]+>/g, "").replace(/[^\p{L}\p{N}\s-]/gu, "").replace(/\s/g, "-");

const plain = (markdown: string): string =>
  markdown.replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/[#*`>|_]+|-{3,}/g, " ").replace(/\s+/g, " ").trim();

/** A page's lines with the ones that are headings marked. A "#" inside a code block is not one. */
function* linesOf(markdown: string): Generator<{ level: number; text: string }> {
  let code = false;
  for (const line of markdown.split("\n")) {
    if (/^\s*```/.test(line)) code = !code;
    const [, marks = "", name = ""] = (!code && /^(#{1,3}) (.*)/.exec(line)) || [];
    yield marks ? { level: marks.length, text: name.trim() } : { level: 0, text: line };
  }
}

function partsOf(pages: Pages): Part[] {
  return Object.entries(pages).flatMap(([page, { title, md }]) => {
    const parts: { id: string; title: string; lines: string[] }[] = [{ id: "", title, lines: [] }];
    for (const { level, text } of linesOf(md)) {
      if (level > 1) parts.push({ id: headingId(text), title: text, lines: [] });
      else if (level === 0) parts.at(-1)?.lines.push(text);
    }
    return parts.map(({ lines, ...part }) => ({ ...part, page, text: plain(lines.join(" ")) }));
  });
}

/** The documentation this version came with. */
export const docsQuery = queryOptions({
  queryKey: appKey("docs"),
  queryFn: async ({ signal }): Promise<Docs> => {
    const docs = await api.get("/api/help/docs", { signal });
    return { ...docs, parts: partsOf(docs.pages) };
  },
  staleTime: Infinity,
});

/** A page's main headings, for the list of contents. */
export const headingsOf = (markdown: string): { id: string; title: string }[] =>
  [...linesOf(markdown)].filter(({ level }) => level === 2).map(({ text }) => ({ id: headingId(text), title: text }));

export interface Result {
  page: string;
  id: string;
  title: string;
  /** The words around what was found. */
  around: string;
  /** Not the words themselves, only something like them. */
  isClose: boolean;
}
const RESULTS = 50;
const BEFORE = 60;
const AROUND = 160;

/** Every part of the documentation that answers a search, the best first. */
export function searchDocs({ pages, parts }: Docs, typed: string): Result[] {
  const search = typed.trim().toLowerCase();
  if (!search) return [];
  const found = parts.flatMap((part) => {
    const { tier, at } = find(`${part.title} ${part.text}`.toLowerCase(), search);
    if (!tier) return [];
    const start = Math.max(0, part.text.toLowerCase().indexOf(at) - BEFORE);
    const inTitle = find(part.title.toLowerCase(), search).tier >= tier;
    const name = pages[part.page]?.title ?? part.page;
    return [{
      rank: tier * 2 + (inTitle ? 1 : 0), page: part.page, id: part.id, title: part.id ? `${name} › ${part.title}` : name,
      around: (start ? "…" : "") + part.text.slice(start, start + AROUND), isClose: tier === 1,
    }];
  });
  return found.toSorted((a, b) => b.rank - a.rank).slice(0, RESULTS);
}
