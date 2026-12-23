import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appQuery, type Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { reloadRepos } from "@/data/repoAdmin";
import { notifyFailure } from "@/ui/notice";

const STEPS = ["checking", "adding", "making"] as const;

/** Makes an invented repository on this computer to look around in, and says how far it is. */
export function useSample(onAdded: (repo: Repo) => void) {
  const { t } = useTranslation("repos");
  const [step, setStep] = useState("");
  const add = useMutation({
    mutationFn: async () => {
      await api.post("/api/setup/sample");
      for (;;) {
        await new Promise((done) => setTimeout(done, 1000));
        const now = await api.get("/api/setup/sample");
        if (now.state === "error") throw new Error(now.error || t("sample.failed"));
        if (now.state === "done") break;
        setStep(now.step ?? "");
      }
      await reloadRepos();
      return (await queryClient.ensureQueryData(appQuery)).repos.find((r) => r.sample);
    },
    onSuccess: (repo) => { if (repo) onAdded(repo); },
    onError: notifyFailure,
  });
  const known = STEPS.find((s) => s === step);
  return { add, step: known ? t(`sample.${known}`) : t("sample.starting") };
}
