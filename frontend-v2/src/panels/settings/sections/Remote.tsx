import { useMutation, useQuery } from "@tanstack/react-query";
import { type ComponentProps, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { notify } from "@/ui/notice";
import { Callout, Field, Note } from "@/ui/parts";
import { SavedInput, Select } from "../controls";
import { useSaving } from "@/ui/useSaving";
import { accessQuery } from "../data";

const split = (text: string) => text.split(/[\s,]+/).filter(Boolean);
const MODES = ["window", "computer", "addresses", "network"] as const;

/** Several addresses, one per line, saved when the box is left. */
function Lines({ value, onSave, ...rest }: Omit<ComponentProps<"textarea">, "value"> & { value: readonly string[]; onSave: (lines: string[]) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <textarea {...rest} value={typed ?? value.join("\n")} spellCheck={false} autoComplete="off" onChange={(e) => setTyped(e.target.value)}
      onBlur={() => { if (typed !== null && split(typed).join() !== value.join()) onSave(split(typed)); setTyped(null); }}
      className="w-full rounded-md border border-bd bg-surface2 p-2 font-mono text-xs font-normal phone:text-base" />
  );
}

/** Who can open KopiaLens and how. All of it is read when KopiaLens starts. */
export function Remote() {
  const { t } = useTranslation(["remote", "common"]);
  const { data: now, error, refetch } = useQuery(accessQuery);
  const save = useMutation({
    mutationFn: (change: Record<string, unknown>) => api.post("/api/access", change as never),
    onSuccess: (next) => { queryClient.setQueryData(accessQuery.queryKey, next as never); notify(t("remote:saved")); },
    onError: () => void refetch(),
  });
  // The addresses have to be there before the choice can be saved, so their box comes first.
  const [adding, setAdding] = useState(false);
  const { shown, choose } = useSaving<string>(now?.access ?? "", (next) => save.mutateAsync({ access: next }));
  if (!now) return error ? <Callout className="flex items-center gap-3"><span className="flex-1">{t("remote:failed")}</span><Button onClick={() => void refetch()}>{t("common:tryAgain")}</Button></Callout> : <Note aria-live="polite">{t("common:loading")}</Note>;
  const access = adding ? "addresses" : shown;
  const pick = (mode: string) => {
    const first = mode === "addresses" && !now.access_addresses.length;
    setAdding(first);
    if (!first) choose(mode);
  };
  const { running } = now;
  const modeName = (mode: string) => { const known = MODES.find((m) => m === mode); return known ? t(`remote:modes.${known}.name`) : mode; };
  const heading = "mb-1 font-medium";
  return (
    <>
      {now.restart_needed && <Callout>{t("remote:restart")}</Callout>}
      {save.error && <Callout role="alert">{save.error.message}</Callout>}
      {now.env.length > 0 && <Note>{t("remote:environment", { names: now.env.join(", ") })}</Note>}
      <div>
        <h3 className={heading}>{t("remote:who")}</h3>
        <div role="radiogroup" aria-label={t("remote:who")} className="space-y-1.5">
          {now.modes.map((mode) => {
            const known = MODES.find((m) => m === mode);
            return (
              <label key={mode} className="flex cursor-pointer items-start gap-2">
                <input type="radio" name="access" className="mt-1" checked={access === mode} disabled={save.isPending} onChange={() => pick(mode)} />
                <span><span className="font-medium">{modeName(mode)}</span>{known && <Note>{t(`remote:modes.${known}.note`)}</Note>}</span>
              </label>
            );
          })}
        </div>
        {access === "addresses" && (
          <Field label={t("remote:allowed")} className="mt-2">
            <Lines rows={3} value={now.access_addresses} data-testid="allowed-addresses" placeholder={"192.168.1.20\n192.168.1.0/24"}
              onSave={(access_addresses) => save.mutate({ access_addresses, ...(adding && { access: "addresses" }) }, { onSuccess: () => setAdding(false) })} />
            <Note className="font-normal">{adding && `${t("remote:addFirst")} `}{t("remote:allowedNote")}</Note>
          </Field>
        )}
        {now.you_are_remote && (now.access === "computer" || now.access === "window") && <Note className="mt-2 text-warn">{t("remote:lockedOut")}</Note>}
        {now.bind_override && <Note className="mt-2">{t("remote:bind", { address: now.bind_override })}</Note>}
      </div>
      <div>
        <h3 className={heading}>HTTPS</h3>
        {now.https_allowed ? (
          <div className="space-y-2">
            <Select value={now.https} aria-label="HTTPS" onChange={(e) => save.mutate({ https: e.target.value })}>{(["auto", "files", "off"] as const).map((id) => <option key={id} value={id}>{t(`remote:https.${id}`)}</option>)}</Select>
            {now.https === "auto" && <Note>{t("remote:https.autoNote")}</Note>}
            {now.https === "files" && (
              <div className="grid gap-2 sm:grid-cols-2">
                <Field label={t("remote:https.certificate")}><SavedInput value={now.https_cert} placeholder="/certs/fullchain.pem" onSave={(https_cert) => save.mutate({ https_cert })} className="font-mono text-xs font-normal" /></Field>
                <Field label={t("remote:https.key")}><SavedInput value={now.https_key} placeholder="/certs/privkey.pem" onSave={(https_key) => save.mutate({ https_key })} className="font-mono text-xs font-normal" /></Field>
              </div>
            )}
          </div>
        ) : <Note>{t("remote:https.desktop")}</Note>}
        {running.cert_info && !running.cert_info.error && <Note className="mt-1 break-all">{t("remote:https.inUse", { day: format.day(running.cert_info.expires ?? 0), fingerprint: running.cert_info.sha256 ?? "" })}</Note>}
      </div>
      <div className="space-y-2">
        <h3 className={heading}>{t("remote:proxy.title")}</h3>
        <Field label={t("remote:proxy.trusted")}><Lines rows={2} value={now.trusted_proxies} placeholder="192.168.1.5" onSave={(trusted_proxies) => save.mutate({ trusted_proxies })} /><Note className="font-normal">{t("remote:proxy.trustedNote")}</Note></Field>
        <Field label={t("remote:proxy.names")}><SavedInput value={now.allowed_hosts.join(", ")} placeholder="kopia.example.com" onSave={(text) => save.mutate({ allowed_hosts: split(text) })} className="font-mono text-xs font-normal" /><Note className="font-normal">{t("remote:proxy.namesNote")}</Note></Field>
      </div>
      {running.bind && <Note>{t(running.proxies?.length ? "remote:runningProxies" : "remote:running", { protocol: running.https ? "https" : "http", address: running.bind, mode: modeName(running.mode ?? "").toLowerCase(), proxies: running.proxies?.join(", ") ?? "" })}</Note>}
    </>
  );
}
