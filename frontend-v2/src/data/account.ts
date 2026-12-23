import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "./areas";
import { queryClient } from "./client";

export type Account = Answer<"/api/account", "get">;
export type Encryption = Answer<"/api/encryption/status", "get">;

/** Who signs in, and whether anyone has to. */
export const accountQuery = queryOptions({ queryKey: appKey("account"), queryFn: ({ signal }) => api.get("/api/account", { signal }) });
/** While this computer's keychain is waiting for an answer, it is asked about again. */
export const encryptionQuery = queryOptions({
  queryKey: appKey("encryption"),
  queryFn: ({ signal }) => api.get("/api/encryption/status", { signal }),
  refetchInterval: ({ state: { data } }) => (data?.remember_state === "waiting" ? 2000 : false),
});

export const isEncrypted = (e: Encryption | undefined): boolean => !!e?.configured && e.level !== "off";

/** Account routes answer with how things stand now. */
export function takeState(answer: unknown): void {
  const { state, status } = (answer ?? {}) as { state?: Account; status?: Encryption };
  if (state) queryClient.setQueryData(accountQuery.queryKey, state);
  if (status) queryClient.setQueryData(encryptionQuery.queryKey, status);
}
export const reloadAccount = (): Promise<unknown> => Promise.all([
  queryClient.invalidateQueries({ queryKey: accountQuery.queryKey }), queryClient.invalidateQueries({ queryKey: encryptionQuery.queryKey }),
]);
