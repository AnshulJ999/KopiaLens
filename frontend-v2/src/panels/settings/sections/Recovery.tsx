import { DotsThree } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { chooseFor, type Covered, recoveryQuery, reloadRecovery, turnKeyOff } from "@/data/recovery";
import { savePassword } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { showCheckKey, useWhyNot } from "@/panels/recovery/CheckKey";
import { showNewKey } from "@/panels/recovery/NewKey";
import { showRenew, stopRenewing } from "@/panels/recovery/Renew";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { DropMenu } from "@/ui/menu/DropMenu";
import type { MenuEntry } from "@/ui/menu/entries";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Callout, Note } from "@/ui/parts";
import { SetButton } from "../controls";
import { openSettings } from "../openSettings";
import { Line } from "./Account";

const TONES = { covered: "ok", only_here: "warn", needs_password: "warn", new_password: "warn", none: undefined, left_out: undefined, impossible: undefined } as const;

const Row = ({ name, note, warn, children, ...rest }: { name: string; note?: ReactNode; warn?: boolean; children: ReactNode; "data-testid"?: string }) => (
  <li {...rest} className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-bd-soft px-3 py-2 last:border-b-0">
    <div className="min-w-40 flex-1"><p className="truncate" translate="no">{name}</p>{note && <Note className={warn ? "text-warn" : ""}>{note}</Note>}</div>
    <span className="flex shrink-0 items-center gap-2">{children}</span>
  </li>
);

/** One repository: whether the key opens it, why not, and what can be done about it. */
function Repository({ row, name, hasMain }: { row: Covered; name: string; hasMain: boolean }) {
  const { t } = useTranslation("recovery");
  const whyNot = useWhyNot();
  const { repo, state } = row;
  // A cloud storage can take a while, and one that doesn't answer minutes
  const put = useMutation({ mutationFn: () => chooseFor({ repo, allow: true }), onSuccess: () => notify(t("allow.done", { name })), onError: notifyFailure });
  const allow = async () => {
    if (await ask({ title: t("allow.title", { name }), body: t("allow.body"), note: t("allow.note"), confirm: t("allow.go") })) put.mutate();
  };
  const enter = async () => {
    const answer = await ask({ title: t("password.title", { name }), body: t("password.body"), confirm: t("password.go"), input: { label: t("form.repo", { name }), type: "password" } });
    if (answer?.value) await savePassword(repo, answer.value).then(() => { notify(t("password.done", { name })); void reloadRecovery(); }, notifyFailure);
  };
  const leave = async () => {
    if (await ask({ title: t("leave.title", { name }), body: t("leave.body"), confirm: t("leave.go") })) await chooseFor({ repo, to: "none" }).then(() => notify(t("leave.done", { name })), notifyFailure);
  };
  const toMain = async () => {
    if (row.own_key && !await ask({ title: t("main.title", { name }), body: t("main.body"), confirm: t("main.go") })) return;
    await chooseFor({ repo, to: "main" }).then(({ state: now }) => {
      const covered = now.repos.find((r) => r.repo === repo)?.state;
      notify(t(covered === "needs_password" ? "main.enter" : "main.done", { name }));
    }, notifyFailure);
  };
  const entries: MenuEntry[] = state === "impossible" ? [] : [
    { id: "own", label: t(row.own_key ? "row.newOwn" : "row.own"), run: () => showNewKey({ only: repo }) },
    ...(hasMain && (row.own_key || state === "left_out") ? [{ id: "main", label: t(row.own_key ? "row.main" : "row.in"), run: () => void toMain() }] : []),
    ...(state === "left_out" || state === "none" ? [] : ["line" as const, { id: "leave", label: t("row.leave"), run: () => void leave() }]),
  ];
  const lacksPassword = state === "needs_password" || state === "new_password";
  const isKept = state === "covered" || state === "only_here";
  const note = isKept ? row.error ? t("why.failed", { reason: row.error }) : state === "only_here" ? t("why.only_here") : row.in_storage ? "" : t("why.copyOnly") : whyNot(row);
  return (
    <Row name={name} data-testid={`recovery-row-${repo}`} note={note} warn={!!row.error || lacksPassword || state === "only_here"}>
      {row.own_key && <Pill>{t("ownKey")}</Pill>}
      {!(row.own_key && state === "covered") && <Pill tone={TONES[state]}>{t(`state.${state}`)}</Pill>}
      {lacksPassword && <Button data-testid={`recovery-enter-${repo}`} onClick={() => void enter()}>{t("row.password")}</Button>}
      {isKept && !row.in_storage && (put.isPending ? <Pill tone="warn">{t("allow.busy")}</Pill> : row.can_allow ? <Button data-testid={`recovery-allow-${repo}`} onClick={() => void allow()}>{t("row.allow")}</Button>
        : row.error && row.may_write && <Button onClick={() => put.mutate()}>{t("row.again")}</Button>)}
      {entries.length > 0 && <DropMenu align="end" entries={entries} button={<Button look="quiet" aria-label={t("row.menu", { name })} data-testid={`recovery-menu-${repo}`} className="w-(--ctl-h) px-0"><DotsThree size={18} weight="bold" /></Button>} />}
    </Row>
  );
}

/** The recovery key: what it opens, and everything that can be done with it. */
export function Recovery() {
  const { t } = useTranslation(["recovery", "common"]);
  const { data: r } = useQuery(recoveryQuery);
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  if (!r) return <Note aria-live="polite">{t("common:loading")}</Note>;
  const nameOf = (id: string) => repos.find((x) => x.id === id)?.name ?? id;
  const { key } = r;
  const hasOwn = r.repos.some((x) => x.own_key);
  const hasApp = r.asks_for !== "repositories";
  const turnOff = async () => {
    const answer = await ask({ title: t("recovery:off.title"), body: t("recovery:off.body"), note: t("recovery:off.copies"), confirm: t("recovery:off.go"), danger: true, ...(hasApp && { input: { label: t(r.asks_for === "account" ? "recovery:form.account" : "recovery:form.encryption"), type: "password" as const } }) });
    if (!answer) return;
    await turnKeyOff(answer.value).then(({ left }) => {
      if (left.length) notifyWarning(t("recovery:off.left", { names: [...new Set(left)].map(nameOf).join(", ") })); else notify(t("recovery:off.done"));
    }, notifyFailure);
  };
  return (
    <>
      {r.renewing.length > 0 && (
        <Callout className="flex flex-wrap items-center gap-2" data-testid="recovery-renewing"><span className="min-w-48 flex-1">{t("recovery:renew.waiting", { count: r.renewing.length })}</span>
          <Button onClick={() => showRenew()}>{t("recovery:renew.open")}</Button><Button look="quiet" onClick={() => void stopRenewing(t)}>{t("recovery:renew.stop.button")}</Button></Callout>
      )}
      {key ? (
        <Line name={t("recovery:made", { day: format.day(key.created) })} note={key.checked > key.created + 60 ? t("recovery:checked", { when: format.ago(key.checked) }) : t("recovery:neverChecked")}>
          <span className="flex flex-wrap gap-2"><SetButton data-testid="recovery-check" onClick={showCheckKey}>{t("recovery:check.button")}</SetButton><SetButton data-testid="recovery-renew-key" onClick={() => showNewKey()}>{t("recovery:row.newMain")}</SetButton></span>
        </Line>
      ) : (
        <Line name={t("recovery:name")} note={<>{t("recovery:what")} <span className="block">{t(r.old_key ? "recovery:none.old" : "recovery:none.note")}</span></>}>
          <span className="flex flex-wrap gap-2"><SetButton data-testid="recovery-have-key" onClick={() => showNewKey({ hasKey: true })}>{t("recovery:none.have")}</SetButton><SetButton look="primary" data-testid="recovery-create" onClick={() => showNewKey()}>{t("recovery:none.create")}</SetButton></span>
        </Line>
      )}
      {(key || hasOwn) && (
        <section className="space-y-1.5">
          <h3 className="text-xs font-semibold">{t("recovery:covers")}</h3>
          <ul className="rounded-md border border-bd text-xs">
            {key && <Row name="KopiaLens" note={!hasApp ? t("recovery:app.none") : !r.kopialens && t("recovery:app.locked")} data-testid="recovery-row-app">{hasApp && <Pill tone={r.kopialens ? "ok" : "warn"}>{t(r.kopialens ? "recovery:state.covered" : "recovery:state.none")}</Pill>}</Row>}
            {r.repos.map((x) => <Repository key={x.repo} row={x} name={nameOf(x.repo)} hasMain={!!key} />)}
          </ul>
          {key && <Note>{t(hasApp ? "recovery:automatic" : "recovery:automaticTyped")}</Note>}
          {!r.copy.folder && <Note>{t("recovery:copy.missing")} <button type="button" className="tap underline" onClick={() => openSettings("indexing")}>{t("recovery:copy.open")}</button></Note>}
          {r.left > 0 && <Note className="text-warn">{t("recovery:left", { count: r.left })}</Note>}
        </section>
      )}
      {key && <div className="border-t border-bd pt-3"><SetButton look="danger-line" data-testid="recovery-off" onClick={() => void turnOff()}>{t("recovery:off.button")}</SetButton></div>}
    </>
  );
}
