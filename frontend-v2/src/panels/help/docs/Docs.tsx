import { ArrowSquareOut, ArrowsOut, Question, SidebarSimple, X } from "@phosphor-icons/react";
import { useEffect, useEffectEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { boot } from "@/boot";
import { useIsPhone } from "@/look/layout";
import { savePrefs, usePref } from "@/state/prefs";
import { IconButton } from "@/ui/Button";
import { notifyFailure } from "@/ui/notice";
import { useLayer } from "@/ui/panel/layers";
import { Panel } from "@/ui/panel/Panel";
import { closeDocs, CONTENTS, type OpenPage, showDocs, useOpenDocs } from "../openDocs";
import { DocsSearch, Reader } from "./Reader";
import "./docs.css";

type View = "popup" | "side";
const keepView = (view: View) => void savePrefs({ docs_view: view }).catch(notifyFailure);

/** The page of the app, or its documentation alone when a page of that is named. */
const pageUrl = (at?: OpenPage): string =>
  `${boot.page}/${at ? `?docs=${encodeURIComponent(at.page)}${at.section ? `#${encodeURIComponent(at.section)}` : ""}` : ""}`;

function ViewButtons({ view, at }: { view: View; at: OpenPage }) {
  const { t } = useTranslation("help");
  const other = view === "popup" ? "side" : "popup";
  return (
    <>
      <IconButton icon={view === "popup" ? SidebarSimple : ArrowsOut} label={t(`docs.as.${other}`)} data-testid="docs-view" className="phone:hidden" onClick={() => keepView(other)} />
      <IconButton icon={ArrowSquareOut} label={t("docs.newWindow")} data-testid="docs-window" onClick={() => window.open(pageUrl(at), "_blank", "noopener")} />
    </>
  );
}

interface Shown { at: OpenPage; search: string; onSearch: (text: string) => void }

/** Beside the app, which stays usable while reading. */
function Side({ at, search, onSearch }: Shown) {
  const { t } = useTranslation(["help", "common"]);
  const { isTop } = useLayer(true, { still: false });
  const onKey = useEffectEvent((e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented && isTop()) closeDocs(); });
  useEffect(() => {
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);
  return (
    <aside aria-label={t("help:docs.title")} data-testid="docs-side" className="kl-from-right fixed inset-y-0 right-0 z-60 flex w-xl max-w-full flex-col border-l border-bd bg-surface shadow-xl">
      <header className="flex shrink-0 items-center gap-1.5 border-b border-bd py-2 pr-2.5 pl-4">
        <h2 className="mr-1 text-[0.9375rem] font-semibold">{t("help:docs.title")}</h2>
        <DocsSearch search={search} onSearch={onSearch} className="flex-1" />
        <ViewButtons view="side" at={at} />
        <IconButton icon={X} label={t("common:close")} data-testid="close-docs" onClick={closeDocs} />
      </header>
      <div className="min-h-0 flex-1"><Reader narrow at={at} search={search} onSearch={onSearch} /></div>
    </aside>
  );
}

function Popup({ at, search, onSearch }: Shown) {
  const { t } = useTranslation("help");
  const phone = useIsPhone();
  const box = <DocsSearch search={search} onSearch={onSearch} className={phone ? "" : "ml-2 max-w-88"} />;
  return (
    <Panel id="docs" size="page" tall title={t("docs.title")} {...(phone ? { top: <div className="px-4 pt-2">{box}</div> } : { beside: box })} tools={<ViewButtons view="popup" at={at} />} onClose={closeDocs}>
      <Reader narrow={false} at={at} search={search} onSearch={onSearch} />
    </Panel>
  );
}

function Docs({ at }: { at: OpenPage }) {
  const [search, setSearch] = useState("");
  const phone = useIsPhone();
  const side = usePref("docs_view") === "side" && !phone;
  return side ? <Side at={at} search={search} onSearch={setSearch} /> : <Popup at={at} search={search} onSearch={setSearch} />;
}

/** The documentation over the app, while a page of it is open. */
export function DocsHost() {
  const open = useOpenDocs((s) => s.open);
  return open && <Docs at={open} />;
}

/** The page an address asks for as `?docs=<page>#<section>`; null for the app itself. */
export function askedDocs(): OpenPage | null {
  const page = new URLSearchParams(location.search).get("docs");
  return page === null ? null : { page: page || CONTENTS, section: decodeURIComponent(location.hash.slice(1)) };
}

/** The documentation in a window of its own. */
export function DocsWindow({ start }: { start: OpenPage }) {
  const { t } = useTranslation(["help", "common"]);
  const [search, setSearch] = useState("");
  const at = useOpenDocs((s) => s.open) ?? start;
  useEffect(() => { showDocs(start.page, start.section); }, [start]);
  useEffect(() => { document.title = t("help:docs.windowTitle"); }, [t]);
  const leave = () => {
    window.close();
    // A window the user opened themself can't be closed from here: it goes to the app instead.
    setTimeout(() => location.assign(pageUrl()), 100);
  };
  return (
    <div className="flex h-full flex-col bg-surface text-sm" data-testid="docs-page-window">
      <header className="flex shrink-0 items-center gap-2 border-b border-bd px-4 py-2.5">
        <Question size={18} className="text-muted" /><h1 className="font-medium">{t("help:docs.title")}</h1>
        <DocsSearch search={search} onSearch={setSearch} className="ml-2 max-w-88 flex-1" />
        <span className="flex-1 phone:hidden" />
        <IconButton icon={X} label={t("common:close")} onClick={leave} />
      </header>
      <div className="min-h-0 flex-1"><Reader narrow={false} at={at} search={search} onSearch={setSearch} /></div>
    </div>
  );
}
