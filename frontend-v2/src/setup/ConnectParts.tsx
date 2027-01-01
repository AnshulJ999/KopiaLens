import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { useSample } from "@/panels/repository/useSample";
import { Button } from "@/ui/Button";
import { Bar, Callout, Field, Input } from "@/ui/parts";
import { Problem } from "./parts";
import { type About, keepRepo, useSetup } from "./state";

/** kopia itself wasn't found on this computer. */
export function FindKopia({ about }: { about: About }) {
  const { t } = useTranslation(["setup", "repos"]);
  const [path, setPath] = useState("");
  const use = useMutation({ mutationFn: () => api.post("/api/setup/kopia", { path: path.trim() }), onSuccess: (kopia) => useSetup.setState({ about: { ...about, kopia } }) });
  return (
    <form className="space-y-2" onSubmit={(e) => { e.preventDefault(); if (path.trim()) use.mutate(); }}>
      <Callout>{t("setup:kopia.missing")}</Callout>
      <div className="flex flex-wrap items-end gap-2">
        <Field label={t("repos:kopia.path")} className="min-w-56 flex-1"><Input value={path} spellCheck={false} onChange={(e) => setPath(e.target.value)} /></Field>
        <Button type="submit" className="h-[2.125rem]" disabled={!path.trim() || use.isPending}>{t("setup:kopia.use")}</Button>
      </div>
      <Problem of={use.error} />
    </form>
  );
}

/** An invented repository to look around in first. */
export function SampleButton() {
  const { t } = useTranslation("setup");
  const isHere = useSetup((s) => s.added.some((r) => r.sample));
  const { add, step } = useSample(keepRepo);
  return (
    <>
      <Button look="quiet" title={t("sample.tip")} disabled={add.isPending || isHere} data-testid="setup-sample" onClick={() => add.mutate()}>{t(add.isPending ? "sample.busy" : isHere ? "sample.done" : "sample.try")}</Button>
      {add.isPending && <span className="flex items-center gap-2 text-xs text-muted"><span className="w-24"><Bar value={null} label={step} /></span>{step}</span>}
    </>
  );
}
