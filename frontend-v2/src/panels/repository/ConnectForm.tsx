import { useIsMutating, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import type { Repo } from "@/data/app";
import { connectionsQuery, providersQuery } from "@/data/repoAdmin";
import { placesQuery } from "@/screens/newbackup/facts";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Callout, Note } from "@/ui/parts";
import { NoFolderAttached } from "./attached";
import { Basics, type Connection, hasSeldom, Identity, KeptIn, type Mode, Name, type Offer, Passwords, Seldom, type Start, useConnection } from "./fields";
import { ExistingKinds, NewPlaceFields, useNewPlace } from "./Kinds";

const SENDING = ["connect-repository"];

/** The button that sends a form. It can stand outside of it, by the form's id. */
export function SendButton({ mode, form }: { mode: Mode; form?: string | undefined }) {
  const { t } = useTranslation("connect");
  const isBusy = useIsMutating({ mutationKey: SENDING }) > 0;
  return <Button type="submit" form={form} look="primary" disabled={isBusy} data-testid="connect-go">{t(isBusy ? mode === "create" ? "create.busy" : "existing.busy" : mode === "create" ? "create.go" : "existing.go")}</Button>;
}

interface FormProps {
  mode: Mode;
  start?: Start | undefined;
  onAdded: (repo: Repo) => void;
  onCancel: () => void;
  /** Its id, where a window around it has its title and its buttons. */
  form?: string;
  /** Told once something is filled in. */
  onTyped?: () => void;
}

/** What is seldom needed, folded away. */
function Advanced({ c, withIdentity }: { c: Connection; withIdentity: boolean }) {
  const { t } = useTranslation("connect");
  return (
    <details className="@container text-xs" data-testid="connect-advanced">
      <summary className="cursor-pointer text-muted select-none">{t("advanced.title")}</summary>
      <Note className="mt-1">{t("advanced.note")}</Note>
      <div className="mt-2 space-y-3">{withIdentity && <Identity c={c} />}<KeptIn c={c} />{hasSeldom(c) && <Seldom c={c} />}</div>
    </details>
  );
}

/** A frame with a title and buttons of its own, or only the form where a window has those. */
function Shell({ mode, form, error, onSend, onCancel, onTyped, canSend = true, children }: Pick<FormProps, "mode" | "form" | "onCancel" | "onTyped"> & { error: Error | null; onSend: () => void; canSend?: boolean; children: React.ReactNode }) {
  const { t } = useTranslation(["connect", "common"]);
  const problem = <p role="alert" className="min-w-0 flex-1 text-xs break-words text-danger">{error?.message}</p>;
  return (
    <form id={form} data-testid="connect-form" className={cn("@container space-y-4", !form && "rounded-md border border-bd p-3")} 
      // Choosing a card is no work that could be lost
      onInput={(e) => { if (!(e.target instanceof HTMLInputElement && e.target.type === "radio")) onTyped?.(); }} onSubmit={(e) => { e.preventDefault(); if (canSend) onSend(); }}>
      {!form && <div className="flex items-center gap-2"><h3 className="flex-1 font-medium">{t(mode === "create" ? "connect:create.title" : "connect:existing.title")}</h3><Button look="quiet" onClick={onCancel}>{t("common:cancel")}</Button></div>}
      {children}
      {form ? error && problem : canSend && <div className="flex items-center gap-3">{problem}<SendButton mode={mode} /></div>}
    </form>
  );
}

/** Connecting to a repository that is there already. */
function Existing({ start, about, onAdded, ...shell }: FormProps & { about: Offer }) {
  const { t } = useTranslation("connect");
  const c = useConnection({ mode: "existing", start, about });
  const [isBrowsing, setIsBrowsing] = useState(false);
  const send = useMutation({ mutationKey: SENDING, mutationFn: () => c.send(), onSuccess: (repo) => { if (repo) onAdded(repo); } });
  const isServer = c.key === "server";
  const asksFirst = isServer && !isBrowsing;
  const picked = () => { setIsBrowsing(false); send.reset(); };
  return (
    <Shell {...shell} error={send.error} onSend={() => send.mutate()} canSend={!asksFirst}>
      {/* What was found is known already, so only what is missing is asked for. */}
      {!start && <ExistingKinds c={c} onPick={picked} />}
      {asksFirst ? (
        <>
          <Callout>{t("server.note")}</Callout>
          <div className="flex flex-wrap gap-2"><Button onClick={() => { c.choose("filesystem"); picked(); }}>{t("server.direct")}</Button><Button data-testid="connect-browse" onClick={() => setIsBrowsing(true)}>{t("server.browse")}</Button></div>
        </>
      ) : (
        <>
          <Basics c={c} />
          {isServer && <Identity c={c} />}
          {c.provider?.password && <Passwords c={c} focus={!!start}><Note>{t(isServer ? "passwordServer" : "passwordExisting")}</Note></Passwords>}
          <Name c={c} />
          <Advanced c={c} withIdentity={!isServer} />
        </>
      )}
    </Shell>
  );
}

/** Making a new one, with the same choice of places as setup. */
function Create({ about, onAdded, ...shell }: FormProps & { about: Offer }) {
  const { t } = useTranslation("setup");
  const c = useConnection({ mode: "create", about });
  const { data: container } = useQuery({ ...connectionsQuery, select: (f) => f.container });
  // Without the drives nothing can be suggested, but a folder can still be typed.
  const { data: places } = useQuery({ ...placesQuery(""), staleTime: 0, refetchOnWindowFocus: true });
  const place = useNewPlace(c, places, !!container?.docker);
  const send = useMutation({ mutationKey: SENDING, mutationFn: () => c.send(place.given()), onSuccess: (repo) => { if (repo) onAdded(repo); } });
  return (
    <Shell {...shell} error={send.error} onSend={() => send.mutate()}>
      <NewPlaceFields place={place} onPick={() => send.reset()}>{container?.docker && !container.attached.length && <NoFolderAttached />}</NewPlaceFields>
      <Passwords c={c}><Callout><Trans t={t} i18nKey="place.password" components={{ b: <b className="font-semibold" /> }} /></Callout></Passwords>
      <Name c={c} />
      <Advanced c={c} withIdentity />
    </Shell>
  );
}

/** Connecting to a repository that exists, or making a new one. */
export function ConnectForm(props: FormProps) {
  const { data } = useQuery(providersQuery);
  if (!data) return null;
  return props.mode === "create" ? <Create {...props} about={data} /> : <Existing {...props} about={data} />;
}
