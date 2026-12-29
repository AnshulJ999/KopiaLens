import { ArrowLeft, MagnifyingGlass } from "@phosphor-icons/react";
import { useParams } from "@tanstack/react-router";
import { useState } from "react";
import { openTab } from "@/address/view";
import { useTranslation } from "react-i18next";
import type { Tab } from "@/address/places";
import { type Repo, repoKind } from "@/data/app";
import { useIsPhone } from "@/look/layout";
import { usePref } from "@/state/prefs";
import { useSearchText } from "@/state/searchText";
import { FitParts } from "@/ui/fit/FitParts";
import { useFit } from "@/ui/fit/useFit";
import { LateInput } from "@/ui/parts";
import { BackblazeIndexButton, BackblazeLine, BackblazeRefreshButton } from "./BackblazeHeader";
import { NewsChip, NewsDot, RestChip, useHeaderNews } from "./chips/HeaderChips";
import { planHeader } from "./chips/plan";
import { IndexButton, IndexLine, RefreshButton, SettingsButton, ThemeButton, TimesButton } from "./HeaderButtons";
import { HelpMenu } from "./HelpMenu";
import { Logo } from "./Logo";
import { Sidebar } from "./PhoneNav";
import { RepoPicker, RepoPickerSize } from "./RepoPicker";
import { AllReposChip } from "./strip/RepoStatus";

interface Props {
  repos: readonly Repo[];
  open: Repo;
  tabs: readonly Tab[];
}

/** Typing here opens the Search tab with it. Clicking into it changes nothing yet. */
function SearchBox({ open, focused }: { open: Repo; focused?: boolean }) {
  const { t } = useTranslation("shell");
  const { tab } = useParams({ strict: false });
  const [text, search] = useSearchText(open.id);
  const kind = repoKind(open);
  return (
    <label className="relative max-w-[clamp(14rem,30vw,30rem)] min-w-36 flex-1 phone:max-w-none">
      <MagnifyingGlass size={16} className="absolute top-1/2 left-3 -translate-y-1/2 text-faint" />
      <LateInput
        key={open.id}
        type="search"
        name="kl-search"
        // Only where pressing the search button is what brought the box up.
        ref={(box) => { if (focused) box?.focus(); }}
        value={text}
        disabled={kind === "server"}
        aria-label={t("header.search")}
        title={kind === "server" ? t("header.searchNeedsIndex") : t("header.searchTip")}
        placeholder={kind === "backblaze" ? t("header.searchBackblaze") : kind === "server" ? t("header.searchOff") : t("header.searchFiles")}
        wait={300}
        onInput={() => { if (tab !== "search") openTab(open.id, "search"); }}
        onCommit={search}
        className="pr-2 pl-9 text-ellipsis disabled:opacity-60"
      />
    </label>
  );
}

const TAP = "grid size-11 shrink-0 place-items-center disabled:opacity-40";

function PhoneHeader({ repos, open, tabs }: Props) {
  const { t } = useTranslation(["shell", "common"]);
  const [searching, setSearching] = useState(false);
  const news = useHeaderNews(open);
  return (
    <header className="kl-head-bar flex h-14 shrink-0 items-center gap-1 border-b border-bd bg-chrome px-1">
      {searching ? (
        <>
          <button type="button" aria-label={t("common:back")} data-testid="search-back" className={TAP} onClick={() => setSearching(false)}><ArrowLeft size={20} /></button>
          <SearchBox open={open} focused />
          <span className="w-2" />
        </>
      ) : (
        <>
          <Sidebar tabs={tabs} repos={repos} open={open} />
          <RepoPicker repos={repos} open={open} />
          <span className="flex-1" />
          <NewsDot news={news} />
          <AllReposChip repos={repos} open={open.id} />
          <button type="button" aria-label={t("header.search")} data-testid="search-button" disabled={repoKind(open) === "server"}
            className={TAP} onClick={() => setSearching(true)}>
            <MagnifyingGlass size={20} />
          </button>
        </>
      )}
    </header>
  );
}

function WideHeader({ repos, open }: Props) {
  const [fit, row] = useFit();
  const kind = repoKind(open);
  const news = useHeaderNews(open);
  const backblaze = kind === "backblaze";
  const indexed = !backblaze && !open.demo;
  const line = backblaze ? <BackblazeLine repo={open.id} /> : indexed && <IndexLine repo={open.id} />;
  const plan = planHeader(fit, news.ids, !!line);
  const status = usePref("repo_status");
  return (
    <header ref={row} className="kl-head-bar @container relative flex h-14 shrink-0 items-center gap-3 border-b border-bd bg-chrome px-4">
      <div data-fixed="logo" className="shrink-0"><Logo /></div>
      {/* Its name gives way last, once the search box is as small as it gets. */}
      <div className="min-w-28"><RepoPicker repos={repos} open={open} /></div>
      <SearchBox open={open} />
      <div className="ml-auto flex shrink-0 items-center gap-2 touch:gap-3">
        {plan.chips.map((id) => <span key={id} className="kl-arrive"><NewsChip id={id} news={news} /></span>)}
        {plan.rest.length > 0 && <RestChip ids={plan.rest} news={news} />}
        {plan.indexLine && line}
        <div data-fixed="buttons" className="flex shrink-0 items-center gap-2 touch:gap-3">
          {status === "top" && <AllReposChip repos={repos} open={open.id} />}
          {indexed && <IndexButton repo={open.id} />}
          {backblaze ? <><BackblazeIndexButton repo={open.id} /><BackblazeRefreshButton repo={open.id} /></> : <RefreshButton repo={open.id} />}
          <TimesButton />
          <ThemeButton />
          <HelpMenu />
          <SettingsButton />
        </div>
      </div>
      <FitParts>
        <span data-fit="picker"><RepoPickerSize open={open} /></span>
        {news.ids.map((id) => <span key={id} data-fit={`chip:${id}`}><NewsChip id={id} news={news} /></span>)}
        <span data-fit="chip:rest"><RestChip ids={news.ids} news={news} /></span>
        {line && <span data-fit="index-line" className="inline-flex">{line}</span>}
      </FitParts>
    </header>
  );
}

export const Header = (props: Props) => (useIsPhone() ? <PhoneHeader {...props} /> : <WideHeader {...props} />);
