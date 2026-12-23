import type { paths } from "./schema.gen";

export type Method = "get" | "post" | "put" | "patch" | "delete";

type Operation<P, M> = P extends keyof paths ? (M extends keyof paths[P] ? paths[P][M] : never) : never;

/** What a route answers; `unknown` while the route has no description. */
export type Answer<P extends string, M extends Method> =
  [Operation<P, M>] extends [never] ? unknown
    : Operation<P, M> extends { responses: { 200: { content: { "application/json": infer R } } } } ? R
      : unknown;

/** What a route takes as its body; `unknown` while the route has no description. */
export type Body<P extends string, M extends Method> =
  [Operation<P, M>] extends [never] ? unknown
    : Operation<P, M> extends { requestBody: { content: { "application/json": infer B } } } ? B
      : unknown;
