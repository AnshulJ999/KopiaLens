import { Star } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { helpQuery } from "@/data/help";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Check, Field, Input, Note, TextArea } from "@/ui/parts";
import { showReport } from "./Report";

const STARS = [1, 2, 3, 4, 5];
const LONGEST = 2000;
/** The check the feedback service makes too: it drops an address that fails it. */
const ADDRESS = /^[^\s@]{1,64}@[^\s@]{1,190}\.[^\s@]{2,}$/;

/** Up to five stars. Clicking the chosen one takes it back. */
function Rating({ value, onChange }: { value: number | null; onChange: (value: number | null) => void }) {
  const { t } = useTranslation("help");
  return (
    <fieldset aria-label={t("feedback.rating")} className="flex items-center">
      {STARS.map((n) => {
        const on = value !== null && n <= value;
        return (
          <button key={n} type="button" aria-pressed={value === n} aria-label={t("feedback.stars", { count: n })} onClick={() => onChange(value === n ? null : n)}
            className={cn("tap px-0.5 touch:p-2", on ? "text-warn" : "text-faint hover:text-muted")}><Star size={16} weight={on ? "fill" : "regular"} /></button>
        );
      })}
    </fieldset>
  );
}

function Buttons({ sent, sending, onSend }: { sent: boolean; sending: boolean; onSend: () => void }) {
  const { t } = useTranslation(["help", "common"]);
  return (
    <>
      <Button onClick={useClosePanel()}>{t(sent ? "common:close" : "common:cancel")}</Button>
      {!sent && <Button look="primary" data-testid="feedback-send" disabled={sending} onClick={onSend}>{t(sending ? "help:feedback.sending" : "help:feedback.send")}</Button>}
    </>
  );
}

function Feedback({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("help");
  const { data: help } = useQuery(helpQuery);
  const [message, setMessage] = useState("");
  const [rating, setRating] = useState<number | null>(null);
  const [email, setEmail] = useState("");
  const [quote, setQuote] = useState(true);
  const send = useMutation({
    mutationFn: async () => {
      if (!message.trim()) throw new Error(t("feedback.empty"));
      if (email.trim() && !ADDRESS.test(email.trim())) throw new Error(t("feedback.badEmail"));
      await api.post("/api/help/feedback", { message, rating, email, quote });
    },
  });
  const optional = <span className="font-normal text-muted">{t("optional")}</span>;
  const system = help && help.os && help.os !== help.install_type ? t("feedback.on", { install: help.install_type, system: help.os }) : help?.install_type ?? "";
  return (
    <Panel id="feedback" size="question" title={t("feedback.title")} onClose={onClose} mayClose={(aside) => !aside || !message.trim() || send.isSuccess}
      footer={{ end: <Buttons sent={send.isSuccess} sending={send.isPending} onSend={() => send.mutate()} /> }}>
      {send.isSuccess ? <output className="block p-4">{t("feedback.thanks")}</output> : (
        <div className="space-y-3 p-4">
          <Field label={t("feedback.what")}><TextArea rows={5} maxLength={LONGEST} value={message} onChange={(e) => setMessage(e.target.value)} /></Field>
          <div className="flex flex-wrap items-center gap-2 text-xs"><span className="font-medium">{t("feedback.sofar")} {optional}</span><Rating value={rating} onChange={setRating} /></div>
          <Field label={<span>{t("feedback.email")} {optional}</span>}><Input type="email" autoComplete="email" value={email} onChange={(e) => setEmail(e.target.value)} /></Field>
          <Check checked={quote} onChange={(e) => setQuote(e.target.checked)}>{t("feedback.quote")}</Check>
          <Note>{t("feedback.also", { version: help?.version ?? "", system })}</Note>
          <Note>{t("feedback.bug")} <Instead onClick={showReport} /></Note>
          {send.error && <p role="alert" className="text-xs text-danger">{send.error.message}</p>}
        </div>
      )}
    </Panel>
  );
}

function Instead({ onClick }: { onClick: () => void }) {
  const { t } = useTranslation("help");
  const close = useClosePanel();
  return <button type="button" className="tap text-fg underline underline-offset-2" onClick={() => { close(); onClick(); }}>{t("feedback.report")}</button>;
}

export const showFeedback = (): void => showPanel((close) => <Feedback onClose={close} />);
