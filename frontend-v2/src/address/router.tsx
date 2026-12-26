import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, createRoute, createRouter, redirect } from "@tanstack/react-router";
import { boot } from "@/boot";
import { type AppState, appQuery, setupQuery } from "@/data/app";
import { queryClient } from "@/data/client";
import { hostQuery } from "@/data/host";
import { startAppearance } from "@/look/appearance";
import { App } from "@/shell/App";
import { CantStart, Starting } from "@/shell/Starting";
import { recall, remember } from "@/state/browser";
import { layoutsQuery } from "@/ui/table/layouts";
import { addressFollows, createHistory } from "./history";
import { type Place, placeFor } from "./places";
import { keepView, searchValues, withoutPanel } from "./views";

const root = createRootRouteWithContext<{ client: QueryClient }>()({
  beforeLoad: async ({ context: { client } }) => {
    const setup = await client.ensureQueryData(setupQuery);
    if (setup.needed && !setup.setup_unlocked) return { app: null };
    const [app] = await Promise.all([client.ensureQueryData(appQuery), client.ensureQueryData(layoutsQuery)]);
    // Menus name this computer's own file manager, and are built when they open.
    void client.prefetchQuery(hostQuery);
    startAppearance(app.settings.kopialens ?? {});
    return { app };
  },
  component: App,
  pendingComponent: Starting,
  errorComponent: CantStart,
});

/** Opens the place an address asked for, or the nearest one that exists. */
function settle(app: AppState | null, wanted: Partial<Place>): void {
  const place = app && placeFor(app, wanted, recall("kl-last-tab", ""));
  if (place && (place.repo !== wanted.repo || place.tab !== wanted.tab)) {
    throw redirect({ to: "/$repo/$tab", params: place, replace: true });
  }
}

const start = createRoute({
  getParentRoute: () => root,
  path: "/",
  // The desktop app opens a repository's own window as "/?repo=2".
  validateSearch: (search: Record<string, unknown>): { repo?: string } =>
    search.repo === undefined ? {} : { repo: String(search.repo) },
  beforeLoad: ({ context, search }) => settle(context.app, search),
});

const repository = createRoute({
  getParentRoute: () => root,
  path: "/$repo",
  beforeLoad: ({ context, params }) => settle(context.app, params),
});

export const place = createRoute({
  getParentRoute: () => root,
  path: "/$repo/$tab",
  validateSearch: searchValues,
  beforeLoad: ({ context, params, search }) => {
    settle(context.app, params);
    keepView(params.repo, params.tab, withoutPanel(search));
    remember("kl-last-tab", params.tab);
  },
});

export const router = createRouter({
  routeTree: root.addChildren([start, repository, place]),
  history: createHistory(),
  basepath: (addressFollows && boot.page) || "/",
  context: { client: queryClient },
  defaultPreload: false,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
