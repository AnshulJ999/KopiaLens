import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { Level } from "@/actions/action";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { engineQuery } from "@/data/engine";
import { writeModeQuery } from "@/data/permissions";
import { showDocs } from "@/panels/help/openDocs";
import { ask } from "@/ui/confirm/confirm";
import { HelpButton } from "@/ui/Help";
import { notify, notifyFailure } from "@/ui/notice";
import { Note } from "@/ui/parts";
import { useSaving } from "@/ui/useSaving";
import { Select } from "../controls";
import { NeedsKopia } from "./NeedsKopia";

type Modes = Answer<"/api/write-mode", "get">;
const LEVELS = ["read_only", "restores", "non_destructive", "full"] as const;

/** What KopiaLens may change, in all repositories and in each. */
type Change = { repo: string | null; mode: Level | null };

export function PermissionLevels() {
  const { t } = useTranslation(["permissions", "actions"]);
  const { data } = useQuery(writeModeQuery);
  const modes = data as unknown as Modes | undefined;
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  const change = useMutation({
    mutationFn: async ({ repo, mode }: Change) => {
      if (!modes) return;
      const before = repo ? modes.repos[repo]?.mode ?? modes.global : modes.global;
      let password: string | null = null;
      if ((mode ?? modes.global) === "full" && before !== "full" && modes.password) {
        const answer = await ask({ title: t("permissions:full.title"), body: t("permissions:full.body"), input: { label: t("permissions:full.password"), type: "password" }, confirm: t("permissions:full.confirm") });
        if (!answer?.value) return;
        password = answer.value;
      }
      const next = await api.post("/api/write-mode", { repo, mode, password });
      queryClient.setQueryData(writeModeQuery.queryKey, next as never);
      notify(t("permissions:changed"));
      void queryClient.invalidateQueries({ queryKey: engineQuery.queryKey });
    },
    onError: notifyFailure,
    onSettled: () => queryClient.invalidateQueries({ queryKey: appKey("write-mode") }),
  });
  const { shown: next, choose } = useSaving<Change | null>(null, (to) => (to ? change.mutateAsync(to) : Promise.resolve()));
  if (!modes) return null;
  const name = (level: string) => t(`actions:level.${level as Level}`);
  const listed = repos.filter((r) => modes.repos[r.id]);
  const choices = modes.modes.map((m) => <option key={m} value={m}>{name(m)}</option>);
  return (
    <>
      <NeedsKopia />
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="flex items-center gap-1.5 font-medium">{t("permissions:all")}<HelpButton label={t("permissions:help")} onClick={() => showDocs("settings", "permissions")} /></span>
        <Select value={next && next.repo === null ? next.mode ?? "" : modes.global} disabled={change.isPending} aria-label={t("permissions:all")} data-testid="permissions-all" onChange={(e) => choose({ repo: null, mode: e.target.value as Level })} className="w-48">{choices}</Select>
      </div>
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
        {LEVELS.map((level) => <div key={level} className="contents"><dt className="font-medium">{name(level)}</dt><dd className="text-muted">{t(`permissions:may.${level}`)}</dd></div>)}
      </dl>
      <Note>{t("permissions:stops")}</Note>
      {listed.length > 0 && (
        <div className="space-y-2">
          <h3 className="border-t border-bd-soft pt-4 text-xs font-semibold">{t("permissions:each")}</h3>
          {listed.map((r) => (
            <label key={r.id} className="flex items-center justify-between gap-3 phone:flex-col phone:items-stretch phone:gap-1">
              <span className="truncate" translate="no">{r.name}</span>
              <Select value={(next?.repo === r.id ? next.mode : modes.repos[r.id]?.override) ?? ""} disabled={change.isPending} data-testid={`permissions-${r.id}`} onChange={(e) => choose({ repo: r.id, mode: (e.target.value || null) as Level | null })} className="w-48 phone:w-full">
                <option value="">{t("permissions:same", { level: name(modes.global) })}</option>{choices}
              </Select>
            </label>
          ))}
        </div>
      )}
      {!modes.password && <Note>{t("permissions:noPassword")}</Note>}
    </>
  );
}
