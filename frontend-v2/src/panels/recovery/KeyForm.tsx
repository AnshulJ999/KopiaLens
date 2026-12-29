import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { type Covered, makeKey, type NewKey, recoveryQuery } from "@/data/recovery";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { download } from "@/ui/download";
import { Callout, Field, Input, Note } from "@/ui/parts";
import { whereOf } from "@/data/repoAdmin";
import { printKey } from "./print";

/** A key can cover it, and doesn't leave it to a key of its own. */
const isAsked = (r: Covered, only: string | undefined): boolean => (only ? r.repo === only : r.state !== "impossible" && r.state !== "left_out" && !r.own_key);

/** What has to be typed before a key is made. `only`: the one repository it is for. */
export function useKeyForm(only?: string) {
  const { t } = useTranslation("recovery");
  const { data: recovery } = useQuery(recoveryQuery);
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  const [password, setPassword] = useState("");
  const [passwords, setPasswords] = useState<Readonly<Record<string, string>>>({});
  const [key, setKey] = useState("");
  const nameOf = (id: string) => repos.find((r) => r.id === id)?.name ?? id;
  /** With its place, which says more on paper. */
  const detailOf = (id: string) => {
    const storage = repos.find((r) => r.id === id)?.storage;
    const where = whereOf(storage?.type ?? "", storage?.config);
    return where ? `${nameOf(id)} (${where})` : nameOf(id);
  };
  const make = useMutation({
    mutationFn: async (hasKey: boolean): Promise<NewKey> => {
      const made = await makeKey({ password, passwords: Object.fromEntries(Object.entries(passwords).filter(([, p]) => p)), ...(hasKey && { key: key.trim() }), ...(only && { repo: only }) });
      const wrong = made.repos.filter((r) => r.state === "wrong").map((r) => nameOf(r.repo));
      if (wrong.length) throw new Error(t("form.wrong", { count: wrong.length, names: wrong.join(", ") }));
      return made;
    },
  });
  return { recovery, only, nameOf, detailOf, password, setPassword, passwords, setPasswords, key, setKey, make, asked: (recovery?.repos ?? []).filter((r) => isAsked(r, only)) };
}
type KeyForm = ReturnType<typeof useKeyForm>;

/** The password of KopiaLens, or where it has none, those of the repositories. */
export function KeyFields({ form, hasKey }: { form: KeyForm; hasKey: boolean }) {
  const { t } = useTranslation("recovery");
  const { recovery, only, asked, make } = form;
  if (!recovery) return null;
  const byRepo = recovery.asks_for === "repositories";
  return (
    <div className="space-y-3">
      {hasKey && <Field label={t("form.key")}><Input value={form.key} spellCheck={false} data-testid="recovery-have" onChange={(e) => form.setKey(e.target.value)} className="font-mono" /></Field>}
      {byRepo ? (
        <>
          <Note>{t(only ? "form.typedOwn" : "form.typed")}</Note>
          {asked.map((r) => (
            <Field key={r.repo} label={t("form.repo", { name: form.nameOf(r.repo) })}>
              <Input type="password" value={form.passwords[r.repo] ?? ""} data-testid={`recovery-password-${r.repo}`} onChange={(e) => form.setPasswords((all) => ({ ...all, [r.repo]: e.target.value }))} />
            </Field>
          ))}
        </>
      ) : (
        <Field label={t(recovery.asks_for === "account" ? "form.account" : "form.encryption")}><Input type="password" value={form.password} autoComplete="current-password" data-testid="recovery-password" onChange={(e) => form.setPassword(e.target.value)} /></Field>
      )}
      {make.error && <p role="alert" className="text-xs break-words text-danger">{make.error.message}</p>}
    </div>
  );
}

/** What the last characters were typed for, and whether the file was saved. */
export interface Proof { ending: string; hasFile: boolean }
export const NO_PROOF: Proof = { ending: "", hasFile: false };

/** The only time a key is seen: ways to keep it, and the proof that it was kept. */
export function KeyShown({ made, own, nameOf, detailOf, proof, onProof }: { made: NewKey; own?: boolean; nameOf: (repo: string) => string; detailOf: (repo: string) => string; proof: Proof; onProof: (next: Proof) => void }) {
  const { t } = useTranslation("recovery");
  const half = (made.key.length - 1) / 2;
  const named = (...states: string[]) => made.repos.filter((r) => states.includes(r.state)).map((r) => nameOf(r.repo));
  const [missing, away] = [named("needs_password"), named("away")];
  const save = () => { download("kopialens-recovery-key.txt", made.file); onProof({ ...proof, hasFile: true }); };
  return (
    <div className="space-y-3">
      <p translate="no" data-testid="recovery-key" className="rounded-md border border-bd bg-surface2 p-3 text-center font-mono text-[1.0625rem] leading-relaxed font-semibold tracking-wide select-all phone:text-base">
        {made.key.slice(0, half)}<br />{made.key.slice(half + 1)}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => copyText(made.key)}>{t("save.copy")}</Button>
        <Button title={t("save.fileTip")} data-testid="recovery-save-file" onClick={save}>{t("save.file")}</Button>
        <Button onClick={() => printKey(made.key, { names: made.repos.filter((r) => r.state === "covered" || r.state === "away").map((r) => detailOf(r.repo)), hasApp: !own, day: format.day(Date.now() / 1000) })}>{t("save.print")}</Button>
      </div>
      <Callout>{t(own ? "save.keepOwn" : "save.keep")}</Callout>
      {missing.length > 0 && <Note className="text-warn">{t("save.notYet", { count: missing.length, names: missing.join(", ") })}</Note>}
      {away.length > 0 && <Note className="text-warn">{t("save.away", { count: away.length, names: away.join(", ") })}</Note>}
      <div className="space-y-1">
        <Field label={t("save.ending")} className="max-w-40"><Input value={proof.ending} maxLength={4} spellCheck={false} autoCapitalize="characters" data-testid="recovery-ending" onChange={(e) => onProof({ ...proof, ending: e.target.value })} className="font-mono uppercase" /></Field>
        <Note>{t("save.endingNote")}</Note>
      </div>
    </div>
  );
}
