import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer, Body } from "@/api/schema";
import { appQuery, type Repo } from "./app";
import { appKey } from "./areas";
import { encryptionQuery } from "./account";
import { queryClient } from "./client";

/** The recovery key: whether there is one, and what it opens. */
export type Recovery = Answer<"/api/recovery", "get">;
export type Covered = Recovery["repos"][number];
/** A key that was made but not confirmed yet. Only the page that asked for it knows it. */
export type NewKey = Answer<"/api/recovery/new", "post">;

export const recoveryQuery = queryOptions({ queryKey: appKey("recovery"), queryFn: ({ signal }) => api.get("/api/recovery", { signal }) });
export const reloadRecovery = (): Promise<void> => queryClient.invalidateQueries({ queryKey: recoveryQuery.queryKey });

/** Most answers say how things stand afterwards. What KopiaLens does behind them follows a moment later. */
function taken<T extends { state: Recovery }>(answer: T): T {
  queryClient.setQueryData(recoveryQuery.queryKey, answer.state);
  void queryClient.invalidateQueries({ queryKey: encryptionQuery.queryKey });
  setTimeout(() => void reloadRecovery(), 2500);
  return answer;
}

export const makeKey = (body: Body<"/api/recovery/new", "post">): Promise<NewKey> => api.post("/api/recovery/new", body);
export const confirmKey = (body: Body<"/api/recovery/confirm", "post">) => api.post("/api/recovery/confirm", body).then(taken);
export const checkKey = (key: string) => api.post("/api/recovery/check", { key }).then(taken);
export const fileOf = (key: string): Promise<string> => api.post("/api/recovery/file", { key }).then((answer) => taken(answer).file);
export const findPassword = (body: Body<"/api/recovery/use", "post">) => api.post("/api/recovery/use", body);
export const chooseFor = (body: Body<"/api/recovery/repository", "post">) => api.post("/api/recovery/repository", body).then(taken);
export const renewPassword = (body: Body<"/api/recovery/renew", "post">) => api.post("/api/recovery/renew", body).then(taken);
export const endRenewing = () => api.post("/api/recovery/renew/end").then(taken);
export const skipKey = () => api.post("/api/recovery/skip").then(taken);
export const turnKeyOff = (password: string) => api.post("/api/recovery/off", { password }).then(taken);

/** Whether somebody should be asked about a key now: none is there, and nobody has said no. */
export const isKeyWanted = (r: Recovery | undefined): boolean => !!r && !r.key && !r.offered;

/** The repositories a key can open, by name. */
export async function namesOf(ids: readonly string[]): Promise<string[]> {
  const { repos } = await queryClient.ensureQueryData(appQuery);
  return ids.map((id) => repos.find((r: Repo) => r.id === id)?.name ?? id);
}
