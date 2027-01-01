// Lets the development and preview servers stand in front of a running KopiaLens: they stamp the page
// the way app/webui.py does, and refuse requests that would change a repository they may not touch.
import { readFile } from "node:fs/promises";
import type { IncomingMessage, ServerResponse } from "node:http";
import path from "node:path";
import type { Connect, Plugin } from "vite";

interface Options {
  /** The KopiaLens that answers. */
  target: string;
  /** Repository ids whose contents may be changed; "all" for a throwaway copy. */
  writable: string[];
  /** Routes that `target` doesn't have yet, and what answers them meanwhile. They only look something up. */
  newRoutes: { target: string; paths: string[] };
}

// Requests other than GET that only look something up, or save how this app looks.
const HARMLESS = new Set([
  "/api/auth/login", "/api/auth/logout", "/api/settings", "/api/settings/table",
  "/api/encryption/unlock", "/api/encryption/unlock-recovery",
  "/api/search/versions", "/api/search/folder-values", "/api/search/folder-versions",
  "/api/folder/detail", "/api/tree/holders", "/api/snapshots/set-reclaim",
  "/api/actions/remove-plan", "/api/actions/remove-detail", "/api/actions/remove-list",
  "/api/actions/folder-reclaim", "/api/actions/batch-detail", "/api/actions/browse-folder",
  "/api/delete/plan", "/api/delete/stats", "/api/prune/plan", "/api/prune/price",
  "/api/policies/resolve", "/api/policies/retention-effect", "/api/policies/preview", "/api/policies/price", "/api/policies/diff",
  "/api/policies/multi-plan", "/api/policies/exclusion-targets", "/api/policies/exclusion-variants",
  "/api/simulate", "/api/simulate/all", "/api/snapshots/analyze", "/api/snapshots/analyze-all",
  "/api/restore/plan", "/api/excluded/include-plan", "/api/newsnap/measure", "/api/disk-lookup/count", "/api/disk-lookup/stop", "/api/disk-lookup/left",
  // KopiaLens's own copy of Backblaze's lists, which are only ever read.
  "/api/backblaze/refresh", "/api/backblaze/exclusions/generate",
  "/api/actions/mount-open", "/api/actions/unmount", "/api/actions/unmount-all", "/api/actions/mount-browse",
  // KopiaLens's own indexing, copies of its settings, and looking for a newer version.
  "/api/index/pause", "/api/index/resume", "/api/index/backups/copy", "/api/config-backups", "/api/help/check-updates", "/api/help/skip-update", "/api/help/changes/seen", "/api/setup/probe",
]);

// Requests that act on the repository they name, dry runs included.
const ON_A_REPO = new Set([
  "/api/jobs/start", "/api/jobs/stop", "/api/stats/description",
  "/api/actions/snapshot-delete", "/api/actions/remove-files", "/api/actions/remove-bat",
  "/api/actions/remove-files-dry-run", "/api/actions/remove-plan-dry-run", "/api/actions/snapshot-delete-dry-run",
  "/api/engine/snapshot", "/api/engine/snapshot-description", "/api/snapshots/pin",
  "/api/policies/save", "/api/policies/restore", "/api/policies/backup", "/api/client/scripts", "/api/index/build", "/api/index/stop",
]);

const PAGE_PARTS = /^\/(api|login|static|shell|devnotes|assets|src|node_modules|vite|@)/;

// A developer add-on's own data (core/devaddons.py), which no repository is made of.
const ADDON_DATA = "/api/devnotes/";

function wantsPage(req: IncomingMessage): boolean {
  const { pathname } = new URL(req.url ?? "/", "http://x");
  return req.method === "GET" && !!req.headers.accept?.includes("text/html") && !PAGE_PARTS.test(pathname);
}

function send(res: ServerResponse, status: number, type: string, body: string): void {
  res.statusCode = status;
  res.setHeader("Content-Type", type);
  res.setHeader("Cache-Control", "no-store");
  res.end(body);
}

/** The appearance and formats KopiaLens stamps onto its own page, moved onto ours. */
async function stamped(target: string, req: IncomingMessage, html: string): Promise<[number, string]> {
  let answer: Response;
  try {
    answer = await fetch(`${target}/`, {
      headers: { accept: "text/html", cookie: req.headers.cookie ?? "" },
      redirect: "manual",
    });
  } catch {
    return [503, `<!doctype html><title>KopiaLens</title><p>KopiaLens isn't running at ${target}.</p>`];
  }
  const theirs = await answer.text();
  if (!answer.ok) return [answer.status, theirs]; // the sign-in page, or why this address is refused
  const attributes = /<html\b([^>]*)>/.exec(theirs)?.[1] ?? ' lang="en"';
  const formats = /window\.KL_OS_FORMATS = (\{.*?\});<\/script>/s.exec(theirs)?.[1]
    ?? JSON.stringify(JSON.parse(/window\.KL_BOOT = (\{.*?\});<\/script>/s.exec(theirs)?.[1] ?? "{}").formats ?? {});
  const addresses = process.env.KOPIALENS_UI_ADDRESSES !== "off";
  const boot = `{"base":"","page":"","homeAssistant":false,"addresses":${addresses},"formats":${formats}}`;
  // Developer add-ons put their markup at the end of the page; an ordinary KopiaLens has none.
  const addons = /<script>window\.__KL_DEVNOTES[\s\S]*?(?=<\/body>)/.exec(theirs)?.[0] ?? "";
  return [200, html
    .replace('<html lang="en"', () => `<html${attributes}`)
    .replace("<!--kl-boot-->", () => `<script>window.KL_BOOT = ${boot};</script>`)
    .replace("</body>", () => `${addons}</body>`)];
}

async function readBody(req: IncomingMessage): Promise<Buffer<ArrayBuffer>> {
  const parts: Buffer[] = [];
  for await (const part of req) parts.push(part as Buffer);
  return Buffer.concat(parts);
}

/** Every repository a request names, in its address or its body. */
function reposNamed(req: IncomingMessage, body: Buffer): string[] {
  const named = new URL(req.url ?? "/", "http://x").searchParams.getAll("repo");
  try {
    const data = JSON.parse(body.toString("utf8") || "{}") as { repo?: unknown; params?: { repo?: unknown } };
    for (const r of [data.repo, data.params?.repo]) if (r !== undefined && r !== null) named.push(String(r));
  } catch { /* not JSON, so it names none */ }
  return named;
}

/** Sends on a request whose body was already read, which the proxy can no longer do. */
async function forward(target: string, req: IncomingMessage, res: ServerResponse, body: Buffer<ArrayBuffer>): Promise<void> {
  const headers = new Headers();
  for (const [name, value] of Object.entries(req.headers)) {
    if (/^(cookie|content-type|accept|x-kopialens-.*)$/.test(name) && typeof value === "string") headers.set(name, value);
  }
  const { method = "POST" } = req;
  const answer = await fetch(target + (req.url ?? "/"), { method, headers, redirect: "manual", ...(method !== "GET" && { body }) });
  res.statusCode = answer.status;
  answer.headers.forEach((value, name) => {
    if (!/^(content-encoding|content-length|transfer-encoding|connection|set-cookie)$/.test(name)) res.setHeader(name, value);
  });
  const cookies = answer.headers.getSetCookie();
  if (cookies.length) res.setHeader("Set-Cookie", cookies);
  res.end(Buffer.from(await answer.arrayBuffer()));
}

/** Passes on what only the process beside it can answer, for someone who is signed in to KopiaLens. */
function answerNew({ target, newRoutes }: Options): Connect.NextHandleFunction {
  return (req, res, next) => {
    if (!newRoutes.paths.includes(new URL(req.url ?? "/", "http://x").pathname)) return next();
    const signedIn = fetch(`${target}/api/disk-lookup`, { headers: { cookie: req.headers.cookie ?? "" }, redirect: "manual" });
    Promise.all([signedIn, readBody(req)])
      .then(async ([asked, body]) => (asked.ok ? forward(newRoutes.target, req, res, body) : send(res, asked.status, "application/json", await asked.text())))
      .catch(next);
  };
}

function guard({ target, writable }: Options): Connect.NextHandleFunction {
  const refuse = (res: ServerResponse, detail: string) => send(res, 403, "application/json", JSON.stringify({ detail }));
  return (req, res, next) => {
    const { pathname } = new URL(req.url ?? "/", "http://x");
    if (req.method === "GET" || req.method === "HEAD" || !pathname.startsWith("/api/")) return next();
    if (writable.includes("all") || HARMLESS.has(pathname) || pathname.startsWith(ADDON_DATA)) return next();
    if (!ON_A_REPO.has(pathname)) return refuse(res, `This preview doesn't send ${req.method} ${pathname}.`);
    readBody(req).then((body) => {
      const repos = reposNamed(req, body);
      const allowed = repos.length > 0 && repos.every((r) => writable.includes(r));
      if (!allowed) return refuse(res, "This preview only changes the test repository.");
      return forward(target, req, res, body);
    }).catch(next);
  };
}

export function backend(options: Options): Plugin {
  const page = (load: (url: string) => Promise<string>): Connect.NextHandleFunction => (req, res, next) => {
    if (!wantsPage(req)) return next();
    load(req.url ?? "/")
      .then((html) => stamped(options.target, req, html))
      .then(([status, html]) => send(res, status, "text/html; charset=utf-8", html))
      .catch(next);
  };
  return {
    name: "kopialens-backend",
    configureServer(server) {
      server.middlewares.use(answerNew(options));
      server.middlewares.use(guard(options));
      server.middlewares.use(page(async (url) => {
        const html = await readFile(path.join(server.config.root, "index.html"), "utf8");
        return server.transformIndexHtml(url, html);
      }));
    },
    configurePreviewServer(server) {
      server.middlewares.use(answerNew(options));
      server.middlewares.use(guard(options));
      server.middlewares.use(page(async () => {
        const html = await readFile(path.join(server.config.root, server.config.build.outDir, "index.html"), "utf8");
        return html.replaceAll('"./assets/', '"/assets/');
      }));
    },
  };
}
