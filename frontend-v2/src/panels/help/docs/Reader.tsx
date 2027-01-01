import { useQuery } from "@tanstack/react-query";
import { type MouseEvent, type ReactNode, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { useIsDark } from "@/look/dark";
import { useIsPhone } from "@/look/layout";
import { cn } from "@/ui/cn";
import { Loading } from "@/ui/Loading";
import { Input, Note } from "@/ui/parts";
import { ViewError } from "@/ui/ViewError";
import { CONTENTS, type OpenPage, showDocs } from "../openDocs";
import { toHtml } from "./markdown";
import { type Docs, docsQuery, headingsOf, searchDocs } from "./pages";

type Go = (page: string, section?: string) => void;
interface Reading { docs: Docs; at: OpenPage; go: Go }

const ITEM = "w-full rounded px-2 py-1 text-left hover:bg-hover";

/** The pages by group, with the headings of the one that is open. */
function Contents({ docs, at, go }: Reading) {
  const { t } = useTranslation("help");
  const list = useRef<HTMLElement>(null);
  // A "?" or a link may open a page far down the list.
  useLayoutEffect(() => { list.current?.querySelector(`[data-page="${CSS.escape(at.page)}"]`)?.scrollIntoView({ block: "nearest" }); }, [at.page]);
  const item = (page: string, name: string) => <button type="button" data-page={page} aria-current={at.page === page ? "page" : undefined} className={cn(ITEM, at.page === page && "bg-sel font-medium")} onClick={() => go(page)}>{name}</button>;
  const headings = headingsOf(docs.pages[at.page]?.md ?? "");
  return (
    <nav ref={list} aria-label={t("docs.pages")} className="w-56 shrink-0 overflow-y-auto border-r border-bd p-2 text-sm">
      {item(CONTENTS, t("docs.contents"))}
      {docs.groups.map((group) => (
        <div key={group.title} className="mt-2">
          <p className="px-2 pt-1 pb-0.5 text-(length:--fs-xs) text-muted">{group.title}</p>
          {group.pages.map((page) => (
            <div key={page}>
              {item(page, docs.pages[page]?.title ?? page)}
              {at.page === page && page !== CONTENTS && (
                <div className="ml-3 border-l border-bd-soft">
                  {headings.map(({ id, title }) => <button key={id} type="button" className={cn("w-full px-2 py-0.5 text-left text-xs hover:text-fg", at.section === id ? "text-fg" : "text-muted")} onClick={() => go(page, id)}>{title}</button>)}
                </div>
              )}
            </div>
          ))}
        </div>
      ))}
    </nav>
  );
}

/** The same choice where there is no room for a list beside the page. */
function PagePicker({ docs, at, go }: Reading) {
  const { t } = useTranslation("help");
  return (
    <div className="shrink-0 border-b border-bd px-4 py-2">
      <select value={at.page} aria-label={t("docs.page")} onChange={(e) => go(e.target.value)} className="h-[2.125rem] w-full rounded-md border border-bd bg-surface2 px-2 text-(length:--fs-md) phone:h-10 phone:text-base">
        <option value={CONTENTS}>{t("docs.contents")}</option>
        {docs.groups.map((group) => <optgroup key={group.title} label={group.title}>{group.pages.map((page) => <option key={page} value={page}>{docs.pages[page]?.title ?? page}</option>)}</optgroup>)}
      </select>
    </div>
  );
}

function Results({ docs, go, search }: Omit<Reading, "at"> & { search: string }) {
  const { t } = useTranslation("help");
  const results = searchDocs(docs, search);
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4" data-testid="docs-results">
      <Note aria-live="polite" className="mb-2">{results.length ? t("docs.results", { count: results.length }) : t("docs.none", { search })}</Note>
      {results.map((r) => (
        <button key={`${r.page}#${r.id}`} type="button" className="block w-full rounded px-2 py-1.5 text-left hover:bg-hover" onClick={() => go(r.page, r.id)}>
          <span className="block text-sm font-medium">{r.title}{r.isClose && <span className="ml-2 text-xs font-normal text-muted">{t("docs.close")}</span>}</span>
          <span className="block text-xs text-muted">{r.around}</span>
        </button>
      ))}
    </div>
  );
}

function Page({ docs, at, go }: Reading) {
  const dark = useIsDark();
  const box = useRef<HTMLElement>(null);
  const html = toHtml(docs.pages[at.page]?.md ?? "", { files: docs.files, dark });
  // `at` is a new object each time a link is followed, so the same one works twice.
  useLayoutEffect(() => {
    const target = at.section && box.current?.querySelector(`[id="doc-${CSS.escape(at.section)}"]`);
    if (target) target.scrollIntoView({ block: "start" });
    else if (box.current) box.current.scrollTop = 0;
  }, [at]);
  const follow = (e: MouseEvent) => {
    const link = e.target instanceof Element ? e.target.closest<HTMLElement>("a[data-section]") : null;
    if (!link) return;
    e.preventDefault();
    go(link.dataset.page ?? at.page, link.dataset.section);
  };
  return (
    // The links inside are links: a key works on them as a click does.
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions, jsx-a11y/click-events-have-key-events, react/no-danger
    <article ref={box} data-testid="docs-page" onClick={follow} className="kl-doc min-h-0 flex-1 overflow-y-auto px-6 py-4 phone:px-4" dangerouslySetInnerHTML={{ __html: html }} />
  );
}

export const DocsSearch = ({ search, onSearch, className }: { search: string; onSearch: (text: string) => void; className?: string }) => {
  const { t } = useTranslation("help");
  return <Input type="search" name="kl-docs-search" value={search} onChange={(e) => onSearch(e.target.value)} placeholder={t("docs.search")} aria-label={t("docs.search")} className={cn("h-8 min-w-0", className)} />;
};

/** The documentation itself, whatever it is shown in: the list of pages, the open page, or what a search found. */
export function Reader({ at, search, onSearch, narrow }: { at: OpenPage; search: string; onSearch: (text: string) => void; narrow: boolean }): ReactNode {
  const { t } = useTranslation("help");
  const phone = useIsPhone();
  const { data: docs, error, refetch } = useQuery(docsQuery);
  if (error) return <ViewError title={t("docs.failed")} error={error} onRetry={() => void refetch()} />;
  if (!docs) return <Loading className="p-6" />;
  const go: Go = (page, section = "") => { onSearch(""); showDocs(page, section); };
  const reading = { docs, go, at: docs.pages[at.page] ? at : { page: CONTENTS, section: "" } };
  const searching = search.trim();
  const beside = !narrow && !phone;
  return (
    <div className="flex h-full min-h-0">
      {beside && <Contents {...reading} />}
      <div className="flex min-w-0 flex-1 flex-col">
        {!beside && !searching && <PagePicker {...reading} />}
        {searching ? <Results docs={docs} go={go} search={searching} /> : <Page {...reading} />}
      </div>
    </div>
  );
}
