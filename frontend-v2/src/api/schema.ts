import type { Routes } from "./routes";

export type Method = "get" | "post" | "put" | "patch" | "delete";

type Route<P, M> = P extends keyof Routes ? (M extends keyof Routes[P] ? Routes[P][M] : never) : never;

/** What a route answers; `unknown` while the route has no description. */
export type Answer<P extends string, M extends Method> = [Route<P, M>] extends [never] ? unknown : Route<P, M> extends { answer: infer A } ? A : unknown;

/** What a route takes as its body; `unknown` while the route has no description. */
export type Body<P extends string, M extends Method> = [Route<P, M>] extends [never] ? unknown : Route<P, M> extends { body: infer B } ? B : unknown;
