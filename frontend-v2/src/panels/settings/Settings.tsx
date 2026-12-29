import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { hostQuery } from "@/data/host";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { showDocs } from "@/panels/help/openDocs";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { find } from "@/ui/find";
import { HelpButton } from "@/ui/Help";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Input, Note } from "@/ui/parts";
import { testId } from "@/ui/testids";
import { APPS, FIELDS, GROUPS, RESET_TOGETHER, type SectionId } from "./fields";
import { useNames } from "./names";
import { useSettingsAt } from "./openSettings";
import { restartKopiaLens } from "./restart";
import { InSection, type Search, Searching } from "./Row";
import { sayReset } from "./sayReset";
import { About } from "./sections/About";
import { Account, Encryption } from "./sections/Account";
import { Appearance } from "./sections/Appearance";
import { Config } from "./sections/Config";
import { General } from "./sections/General";
import { Licence } from "./sections/Licence";
import { Advanced, BackblazeSettings, Desktop, DiskScan, Experimental, Indexing, Updates } from "./sections/Lists";
import { Notifications } from "./sections/Notifications";
import { PermissionLevels } from "./sections/Permissions";
import { Recovery } from "./sections/Recovery";
import { Remote } from "./sections/Remote";
import { Repositories } from "./sections/Repositories";
import { Tokens } from "./sections/Tokens";
import { resetSettings, useChanged, useValue } from "./values";

const SECTIONS: Record<SectionId, () => ReactNode> = {
  general: General, appearance: Appearance, desktop: Desktop, notifications: Notifications, repositories: Repositories, indexing: Indexing, diskscan: DiskScan, backblaze: BackblazeSettings,
  account: Account, encryption: Encryption, recovery: Recovery, remote: Remote, permissions: PermissionLevels, tokens: Tokens, licence: Licence, updates: Updates, config: Config, advanced: Advanced, experimental: Experimental, about: About,
};

/** The page of the documentation that explains a section. */
const DOCS: Partial<Record<SectionId, readonly [page: string, part?: string]>> = {
  general: ["settings", "general"], appearance: ["settings", "appearance"], desktop: ["settings", "desktop-app"], notifications: ["notifications"],
  repositories: ["repositories"], indexing: ["settings", "indexing"], diskscan: ["disk-scanning"], backblaze: ["settings", "backblaze"],
  account: ["sign-in"], encryption: ["encryption"], recovery: ["recovery-key"], remote: ["remote-access"], permissions: ["settings", "permissions"], tokens: ["api-tokens"],
  licence: ["licensing"], updates: ["usage-stats"], config: ["settings", "config"], advanced: ["settings", "advanced"], experimental: ["settings"], about: ["settings", "about"],
};

/** Which sections have matches, and how many. */
function useCounts() {
  const [counts, setCounts] = useState<Partial<Record<SectionId, number>>>({});
  const count = useCallback((id: SectionId) => {
    const add = (n: number) => setCounts((all) => ({ ...all, [id]: (all[id] ?? 0) + n }));
    add(1);
    return () => add(-1);
  }, []);
  return { counts, count };
}

/** Everything a page can put back to what it came with, once it is asked for. */
function ResetPage({ id }: { id: SectionId }) {
  const { t } = useTranslation("settings");
  const changed = useChanged(RESET_TOGETHER.filter((key) => FIELDS[key].in === id));
  const { labelOf, standardOf } = useNames();
  if (!changed.length) return null;
  const reset = async () => {
    const facts = changed.slice(0, 12).map((key) => [labelOf(key), standardOf(key)] as const);
    const more = changed.length - facts.length;
    if (!await ask({ title: t("reset.page", { count: changed.length }), body: t("reset.these"), facts: more > 0 ? [...facts, ["", t("reset.more", { count: more })]] : facts, confirm: t("reset.confirm", { count: changed.length }) })) return;
    sayReset(await resetSettings(changed));
  };
  return <div className="flex justify-end border-t border-bd-soft pt-3"><Button onClick={() => void reset()}>{t("reset.pageButton")}</Button></div>;
}

/** One section's rows, or while searching, those that match under its name. */
function Part({ id, search, hits, onOpen }: { id: SectionId; search: Search | null; hits: number; onOpen: () => void }) {
  const { t } = useTranslation("settings");
  const Body = SECTIONS[id];
  const title = t(`sections.${id}`);
  const words = `${title} ${t(`words.${id}`)}`.toLowerCase();
  const isApp = APPS.has(id);
  const inside = useMemo(() => (isApp ? t(`inside.${id}` as "inside.account").split("|") : []), [isApp, id, t]);
  const matching = search && !search.changed ? inside.filter((x) => find(x.toLowerCase(), search.text).tier > 0) : [];
  const named = !!search && !search.changed && find(words, search.text).tier > 0;
  const whole = !!search && !search.changed && find(title.toLowerCase(), search.text).tier >= 2;
  const shows = !search || (isApp ? named || matching.length > 0 : hits > 0 || named);
  const at = useMemo(() => ({ id, whole }), [id, whole]);
  if (isApp && search && !shows) return null;
  return (
    <section hidden={!shows} aria-label={title} data-testid={`settings-${id}`} className="space-y-4">
      {search && (
        <div className="flex items-center gap-3 border-b border-bd-soft pb-1.5 text-xs">
          <span className="shrink-0 font-semibold">{title}</span><span className="min-w-0 flex-1 truncate text-muted">{matching.slice(0, 3).join(" · ")}</span>
          <Button look="quiet" onClick={onOpen}>{t("search.open")}</Button>
        </div>
      )}
      {!(search && isApp) && <InSection value={at}><Body /></InSection>}
      {!search && <ResetPage id={id} />}
    </section>
  );
}

export function Settings({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation(["settings", "common"]);
  const phone = useIsPhone();
  const saved = useSettingsAt((s) => s.at);
  const at = saved ?? (phone ? null : "general");
  const go = (id: SectionId | null) => useSettingsAt.setState({ at: id });
  const [typed, setTyped] = useState("");
  const { counts, count } = useCounts();
  const { value: experimental } = useValue("experimental");
  const text = typed.trim().toLowerCase();
  const search = useMemo((): Search | null => (text ? { text, changed: text === "changed" } : null), [text]);
  const box = useRef<HTMLInputElement>(null);
  const isSearching = search !== null;
  const searching = useMemo(() => ({ search, count }), [search, count]);

  // Ctrl+F or "/" goes to the search while Settings is what is open.
  const onKey = useEffectEvent((e: KeyboardEvent) => {
    if (!(e.target instanceof Element) || !e.target.closest(`[data-testid="${testId.panel("settings")}"]`)) return;
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
    if (((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") || (e.key === "/" && !typing)) { e.preventDefault(); box.current?.select(); }
  });
  useEffect(() => {
    const listen = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, []);

  const groups = GROUPS.map(([group, ids]) => [group, ids.filter((id) => id !== "experimental" || experimental)] as const);
  const all = groups.flatMap(([, ids]) => ids);
  const open = at && all.includes(at) ? at : at && "advanced";
  const total = all.reduce((n, id) => n + (counts[id] ?? 0), 0);
  const docs = open ? DOCS[open] : undefined;
  const list = (
    <nav aria-label={t("settings:title")} className="w-44 shrink-0 overflow-y-auto border-r border-bd p-2 phone:w-full phone:border-0">
      {groups.map(([group, ids]) => (
        <div key={group} className="mb-2">
          <p className="px-2 pt-1 pb-0.5 text-(length:--fs-xs) text-faint">{t(`settings:groups.${group}`)}</p>
          {ids.map((id) => (
            <button key={id} type="button" aria-current={!isSearching && open === id ? "page" : undefined} data-testid={`settings-nav-${id}`} onClick={() => { setTyped(""); go(id); }}
              className={cn("flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-hover touch:py-2.5", !isSearching && open === id && "bg-sel font-medium hover:bg-sel", isSearching && !counts[id] && "opacity-50")}>
              <span className="flex-1">{t(`settings:sections.${id}`)}</span>{isSearching && !!counts[id] && <span className="rounded-full bg-sel px-1.5 text-(length:--fs-xs) text-muted">{counts[id]}</span>}
            </button>
          ))}
        </div>
      ))}
    </nav>
  );
  return (
    <Panel id="settings" size="wide" tall title={phone && open && !isSearching ? t(`settings:sections.${open}`) : t("settings:title")} onClose={onClose}
      {...(phone && open && !isSearching && { onBack: () => go(null) })}
      beside={(
        <>
          {docs && <HelpButton label={t("settings:docs")} onClick={() => showDocs(...docs)} />}
          <Input ref={box} type="search" value={typed} onChange={(e) => setTyped(e.target.value)} placeholder={t("settings:search.hint")} aria-label={t("settings:search.hint")} title={t("settings:search.tip")} data-testid="settings-search"
            onKeyDown={(e) => { if (e.key === "Escape" && typed) { e.stopPropagation(); setTyped(""); } }} className="ml-2 h-8 max-w-88 min-w-0 flex-1 phone:h-9" />
        </>
      )}
      footer={{ bar: <Footer /> }}>
      <div className="flex h-full">
        {(!phone || (!open && !isSearching)) && list}
        {(open || isSearching) && (
          // Another section starts at its top.
          <div key={isSearching ? "search" : open} data-testid="settings-body" className="min-w-0 flex-1 overflow-y-auto p-4">
            <Searching value={searching}>
              {isSearching ? (
                <div className="space-y-6">
                  <Note data-testid="settings-results">{total ? t("settings:search.results", { count: total }) : null}</Note>
                  {all.map((id) => <Part key={id} id={id} search={search} hits={counts[id] ?? 0} onOpen={() => { setTyped(""); go(id); }} />)}
                  {!total && <NothingFound text={typed.trim()} changed={search.changed} onClear={() => setTyped("")} />}
                </div>
              ) : open && <Part key={open} id={open} search={null} hits={0} onOpen={() => undefined} />}
            </Searching>
          </div>
        )}
      </div>
    </Panel>
  );
}

function NothingFound({ text, changed, onClear }: { text: string; changed: boolean; onClear: () => void }) {
  const { t } = useTranslation(["settings", "common"]);
  const names = GROUPS.flatMap(([, ids]) => ids).some((id) => APPS.has(id) && find(`${t(`settings:sections.${id}`)} ${t(`settings:words.${id}`)} ${t(`settings:inside.${id}` as "settings:inside.account")}`.toLowerCase(), text.toLowerCase()).tier > 0);
  if (names && !changed) return null;
  return <Note>{changed ? t("settings:search.noneChanged") : t("settings:search.none", { text })} <button type="button" className="underline" onClick={onClear}>{t("common:clear")}</button></Note>;
}

function Footer() {
  const { t } = useTranslation(["settings", "common"]);
  const { data: host } = useQuery(hostQuery);
  const thin = useDesign<"today" | "thin">("setfooter", "today") === "thin";
  const button = thin ? "h-6.5" : "h-8 px-3 text-base";
  const close = useClosePanel();
  return (
    <div className={cn("flex items-center gap-2", thin && "-my-1")}>
      <Note className="min-w-0 flex-1"><Trans t={t} i18nKey="settings:footer" components={{ mark: <span className="text-warn" /> }} /></Note>
      {host?.restart && <Button className={button} data-testid="app-restart" onClick={() => void restartKopiaLens(host.restart)}>{t("settings:restartButton")}</Button>}
      <Button className={button} onClick={close}>{t("common:close")}</Button>
    </div>
  );
}
