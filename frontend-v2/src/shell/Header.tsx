import { ArrowLeft, MagnifyingGlass } from "@phosphor-icons/react";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Tab } from "@/address/places";
import { type Repo, repoKind } from "@/data/app";
import { useIsPhone } from "@/look/layout";
import { useSearchText } from "@/state/searchText";
import { FitParts } from "@/ui/fit/FitParts";
import { useFit } from "@/ui/fit/useFit";
import { NewsChip, NewsDot, RestChip, useHeaderNews } from "./chips/HeaderChips";
import { planHeader } from "./chips/plan";
import { IndexButton, IndexLine, RefreshButton, ThemeButton, TimesButton } from "./HeaderButtons";
import { Logo } from "./Logo";
import { Sidebar } from "./PhoneNav";
import { RepoPicker } from "./RepoPicker";
import { AllReposChip } from "./strip/RepoStatus";

interface Props {
  repos: readonly Repo[];
  open: Repo;
  tabs: readonly Tab[];
}

/** Typing here opens the Search tab with it. Clicking into it changes nothing yet. */
function SearchBox({ open, focused }: { open: Repo; focused?: boolean }) {
  const { t } = useTranslation("shell");
  const navigate = useNavigate();
  const { tab } = useParams({ strict: false });
  const { text, setText } = useSearchText();
  const kind = repoKind(open);
  return (
    <label className="relative max-w-[clamp(14rem,30vw,30rem)] min-w-40 flex-1 phone:max-w-none">
      <MagnifyingGlass size={16} className="absolute top-1/2 left-3 -translate-y-1/2 text-faint" />
      <input
        type="search"
        name="kl-search"
        autoComplete="off"
        // Only where pressing the search button is what brought the box up.
        ref={(box) => { if (focused) box?.focus(); }}
        value={text}
        disabled={kind === "server"}
        aria-label={t("header.search")}
        title={kind === "server" ? t("header.searchNeedsIndex") : t("header.searchTip")}
        placeholder={kind === "backblaze" ? t("header.searchBackblaze") : kind === "server" ? t("header.searchOff") : t("header.searchFiles")}
        onChange={(e) => {
          setText(e.target.value);
          if (tab !== "search") void navigate({ to: "/$repo/$tab", params: { repo: open.id, tab: "search" } });
        }}
        className="h-[2.125rem] w-full rounded-md border border-bd bg-surface2 pr-2 pl-9 text-(length:--fs-md) text-ellipsis disabled:opacity-60 phone:h-10 phone:text-base"
      />
    </label>
  );
}

const TAP = "grid size-11 shrink-0 place-items-center disabled:opacity-40";

function PhoneHeader({ repos, open, tabs }: Props) {
  const { t } = useTranslation(["shell", "common"]);
  const [searching, setSearching] = useState(false);
  const news = useHeaderNews(repos, open);
  return (
    <header className="flex h-14 shrink-0 items-center gap-1 border-b border-bd bg-chrome px-1">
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
  const news = useHeaderNews(repos, open);
  const indexed = kind !== "backblaze" && !open.demo;
  const plan = planHeader(fit, news.ids, indexed);
  return (
    <header ref={row} className="@container relative flex h-14 shrink-0 items-center gap-3 border-b border-bd bg-chrome px-4">
      <div data-fixed="logo" className="shrink-0"><Logo /></div>
      <div data-fixed="picker" className="shrink-0"><RepoPicker repos={repos} open={open} /></div>
      <SearchBox open={open} />
      <div className="ml-auto flex shrink-0 items-center gap-2 touch:gap-3">
        {plan.chips.map((id) => <span key={id} className="kl-arrive"><NewsChip id={id} news={news} /></span>)}
        {plan.rest.length > 0 && <RestChip ids={plan.rest} news={news} />}
        {plan.indexLine && <IndexLine repo={open.id} />}
        <div data-fixed="buttons" className="flex shrink-0 items-center gap-2 touch:gap-3">
          {indexed && <IndexButton repo={open.id} />}
          {kind !== "backblaze" && <RefreshButton repo={open.id} />}
          <TimesButton />
          <ThemeButton />
        </div>
      </div>
      <FitParts>
        {news.ids.map((id) => <span key={id} data-fit={`chip:${id}`}><NewsChip id={id} news={news} /></span>)}
        <span data-fit="chip:rest"><RestChip ids={news.ids} news={news} /></span>
        {indexed && <span data-fit="index-line"><IndexLine repo={open.id} /></span>}
      </FitParts>
    </header>
  );
}

export const Header = (props: Props) => (useIsPhone() ? <PhoneHeader {...props} /> : <WideHeader {...props} />);
