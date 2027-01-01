// The online demo: every visitor gets a KopiaLens server of their own, on a copy of the same invented data.
//
//   DEMO_DATA=<data folder> DEMO_SERVER=<kopialens-server> DEMO_UI=<frontend-v2/dist> node gateway.mjs
//
// The servers listen on this machine only. What a demo can't need, or what would reach outside of it, is refused here,
// so the app itself has no code for it. No packages are needed.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, copyFileSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const env = (name, usual) => process.env[name] || usual;
const PORT = Number(env("PORT", "7850"));
const DATA = env("DEMO_DATA", "/demo/data");
const SERVER = env("DEMO_SERVER", "/app/kopialens-server");
const UI = env("DEMO_UI", "/app/ui");
const DOCS = env("DEMO_DOCS", "");
const WORK = env("DEMO_WORK", join(tmpdir(), "kopialens-demo"));
/** One copy beside the visitors' folders, so that they can share its large tables wherever the data comes from. */
const FIRST = join(WORK, "first");
/** Where the page with the bar may be embedded, besides here. */
const PARENTS = env("DEMO_PARENTS", "https://kopialens.com https://www.kopialens.com");
const MOST = Number(env("DEMO_SESSIONS", "8"));
/** Visits one address may have at the same time. */
const MOST_EACH = Number(env("DEMO_SESSIONS_EACH", "3"));
/** The header a proxy in front puts the visitor's address in, such as cf-connecting-ip. Without one it is the connection's own. */
const ADDRESS = env("DEMO_ADDRESS_HEADER", "").toLowerCase();
/** What one visitor's server may take, and what may be sent to one visitor, in megabytes. */
const MEMORY_EACH = Number(env("DEMO_MEMORY_EACH", "300"));
const SENT_EACH = Number(env("DEMO_SENT_EACH", "250")) * 1e6;
/** Requests of one visitor that are answered at the same time. */
const AT_ONCE = 48;
const IDLE = Number(env("DEMO_IDLE_MINUTES", "10")) * 60_000;
const LONGEST = Number(env("DEMO_LONGEST_MINUTES", "90")) * 60_000;
const SPARE = Number(env("DEMO_SPARE", "1"));
const COOKIE = "kl_demo";
const LARGEST_BODY = 1 << 20;
const LARGE = 64 << 10;
const NOW = JSON.parse(readFileSync(join(DATA, "demo.json"), "utf8")).now;

const REFUSED = "This is switched off in the online demo. It works in the app you download.";
/** Every write that is let through. All of them are played or stay in the visitor's own copy. */
const WRITES = [
  /^\/api\/settings$/, /^\/api\/settings\/table$/, /^\/api\/help\/changes\/seen$/, /^\/api\/onboarding\/(dismiss|close|finish)$/,
  /^\/api\/actions\/(batch-detail|remove-bat|remove-list|snapshot-delete|remove-detail|remove-plan)$/, /^\/api\/jobs\/(start|stop)$/, /^\/api\/tasks\/cancel$/,
  /^\/api\/index\/(pause|resume|build|stop)$/, /^\/api\/snapshots\/(analyze|analyze-all|set-reclaim)$/, /^\/api\/excluded\/include-plan$/,
  /^\/api\/drives\/(missing\/aside|presence)$/, /^\/api\/recoveries\/[\w-]+$/, /^\/api\/newsnap\/measure$/, /^\/api\/restore\/plan$/,
  /^\/api\/policies\/(save|resolve|multi-plan|diff|price|preview|exclusion-targets|exclusion-variants|retention-effect)$/, /^\/api\/delete\/(plan|stats)$/,
  /^\/api\/simulate(\/all)?$/, /^\/api\/prune\/(plan|price)$/, /^\/api\/folder\/detail$/, /^\/api\/search\/(folder-versions|folder-values|versions)$/,
  /^\/api\/tree\/holders$/, /^\/api\/backblaze\/exclusions\/generate$/,
];
/** Every read that is let through: what the sample can answer. What looks at the computer it runs on isn't here. */
const READS = [
  /^\/next(\/|$)/, /^\/(assets|static)\//, /^\/(favicon\.ico|favicon\.svg|manifest\.webmanifest|health)$/,
  /^\/api\/(access|account|approvals|audit|churn|client|config-backups|dashboard|disk-lookup|drives|licence|recoveries|recovery|repos|search|snapshots|sources|stats|tasks|tree|validate|write-mode)$/,
  /^\/api\/actions\/(mounts|purge-plan)$/, /^\/api\/app\/(about|autostart|host|notices)$/, /^\/api\/cli\/equivalent$/, /^\/api\/disk-lookup\/computers$/,
  /^\/api\/backblaze\/(churn|excluded\/(drives|kopia-coverage|list)|exclusions|export|folder|group-by-folder|health|left|naming-gap|overview|path-status|queue|search|sessions|stats|status)$/,
  /^\/api\/drives\/(beside-backblaze|browse|check|differences|files|lost|lost\/(files|sums)|missing|missing\/files|only-backed-up|snapshots|sums)$/, /^\/api\/recoveries\/plan$/,
  /^\/api\/encryption\/status$/, /^\/api\/engine\/(alerts|repo|sources|status)$/, /^\/api\/excluded\/(drives|include-cmds|list|reasons|why)$/, /^\/api\/folder\/(contents|policy|summary|versions)$/,
  /^\/api\/help\/(changes|docs|docs\/file|info|usage-preview)$/, /^\/api\/index\/(backups|freshness|log|notices|pause|pending|runs|status)$/, /^\/api\/jobs\/(list|status)$/, /^\/api\/logs\/app$/,
  /^\/api\/newsnap\/(check|places|source)$/, /^\/api\/onboarding\/state$/, /^\/api\/policies\/(backup-file|backups|detail|ignore-files|meta|overview|path-status|restore-cmd|stored-prices)$/,
  /^\/api\/prune\/outliers$/, /^\/api\/restore\/check\/[\w-]+$/, /^\/api\/search\/(all-repos|breakdown|detail|export|group-by-folder|mixed|versions)$/, /^\/api\/settings\/(defaults|tables)$/,
  /^\/api\/setup\/(providers|sample)$/, /^\/api\/snapshots\/(analyze-status|browse|delete-preview|diff)$/, /^\/api\/tasks\/detail$/,
];
/** The folder picker looks at the computer; here it gets the sample's folders. */
const PICKER = "/api/actions/folders";
/** Settings that only change how the page looks and sorts. */
const LOOKS = /^(theme|themes?_\w+|accent\w*|density\w*|number_style|byte_units|date_style|clock|time_format|tab_order|file_icons|page_size|start_page|search_\w+|churn_\w+|group_depth\w*|\w+_by_repo|policy_\w+|header_\w+|dashboard_\w+|overview\w*|show_\w+|bz_churn_\w+|bz_queue_\w+|task_view|ask_snapshot_now|restore_open|page_address|folder_picker)$/;

const sessions = new Map();
const spares = [];
/** Visits that are about to begin, by address: they count before their server answers. */
const coming = new Map();
let isEnding = false;
const log = (...words) => console.log(new Date().toISOString().slice(0, 19), ...words);

/** A visitor's folder. Large tables are never changed in place, so all copies share them. */
function copied(from, to) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const [source, target] = [join(from, entry.name), join(to, entry.name)];
    if (entry.isDirectory()) copied(source, target);
    else if (entry.name.endsWith(".parquet") && statSync(source).size > LARGE) { try { linkSync(source, target); } catch { copyFileSync(source, target); } }
    else copyFileSync(source, target);
  }
}

const freePort = () => new Promise((done, failed) => {
  const probe = net.createServer().once("error", failed).listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); });
});

async function begin() {
  const id = randomBytes(18).toString("base64url");
  const folder = join(WORK, id);
  copied(FIRST, join(folder, "data"));
  const [port, tray] = [await freePort(), await freePort()];
  const home = join(folder, "home");
  mkdirSync(home, { recursive: true });
  const child = spawn(SERVER, ["--server"], {
    cwd: folder, stdio: "ignore", windowsHide: true,
    // Nothing of this machine's own environment goes in
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, TEMP: folder, TMPDIR: folder, HOME: home, USERPROFILE: home, APPDATA: home, LOCALAPPDATA: home, ProgramData: home, TZ: process.env.TZ,
      KOPIALENS_DATA_DIR: join(folder, "data"), KOPIALENS_PORT: String(port), KOPIALENS_TRAY_PORT: String(tray), KOPIALENS_BIND_HOST: "127.0.0.1", KOPIALENS_PROFILE: "desktop",
      KOPIALENS_HTTPS: "off", KOPIALENS_KEYCHAIN: "off", KOPIALENS_NO_UPDATE_CHECK: "1", KOPIALENS_NO_USAGE_STATS: "1", KOPIALENS_UI: UI, KOPIALENS_DOCS: DOCS, KOPIALENS_CLOCK: NOW,
      KOPIALENS_LICENCE_SERVICE: "http://127.0.0.1:9/", KOPIALENS_CHECKIN_URL: "http://127.0.0.1:9/",
    },
  });
  const session = { id, folder, port, child, began: Date.now(), used: Date.now(), open: 0, sent: 0 };
  child.on("exit", () => end(session));
  child.on("error", (e) => { log("a server didn't start:", e.message); end(session); });
  for (let i = 0; i < 300; i++) {
    if (child.exitCode !== null) throw new Error("the server ended at its start");
    if (await fetch(`http://127.0.0.1:${port}/health`).then((r) => r.ok, () => false)) {
      // Its first comparison of the drives takes a moment, so it is made before somebody waits for it
      fetch(`http://127.0.0.1:${port}/api/drives/sums`).catch(() => {});
      return session;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
  end(session);
  throw new Error("the server didn't answer");
}

function end(session) {
  if (session.isOver) return;
  session.isOver = true;
  sessions.delete(session.id);
  const at = spares.indexOf(session);
  if (at >= 0) spares.splice(at, 1);
  session.child.kill();
  setTimeout(() => rmSync(session.folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }), 500).unref();
}

let filling = null;
function fill() {
  if (isEnding || filling || spares.length >= SPARE || sessions.size + spares.length >= MOST) return;
  filling = begin().then((s) => { s.isOver || spares.push(s); }, (e) => log("no spare server:", e.message)).finally(() => { filling = null; fill(); });
}

const number = (file) => { try { return Number(readFileSync(file, "utf8")); } catch { return NaN; } };
/** Whether the container has memory for one more. Without a limit there is nothing to compare, and the count decides. */
function hasMemory() {
  const [most, now] = [number("/sys/fs/cgroup/memory.max"), number("/sys/fs/cgroup/memory.current")];
  return !(most > 0 && now > 0) || now + 130e6 < most * 0.92;
}
/** What a server takes, in megabytes (on Linux). */
const taken = (session) => { try { return Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${session.child.pid}/status`, "utf8"))?.[1] ?? 0) / 1024; } catch { return 0; } };

const addressOf = (req) => String((ADDRESS && req.headers[ADDRESS]) || req.socket.remoteAddress || "").slice(0, 64);

async function enter(address) {
  const soon = [...coming.values()].reduce((all, n) => all + n, 0);
  const theirs = [...sessions.values()].filter((s) => s.address === address).length + (coming.get(address) ?? 0);
  if (sessions.size + soon >= MOST || theirs >= MOST_EACH) return null;
  coming.set(address, (coming.get(address) ?? 0) + 1);
  try {
    if (!spares.length && filling) await filling;
    const session = spares.shift() ?? (hasMemory() ? await begin() : null);
    if (!session) return null;
    session.address = address;
    session.began = session.used = Date.now();
    sessions.set(session.id, session);
    log(`visitors: ${sessions.size}`);
    return session;
  } finally {
    const left = coming.get(address) - 1;
    if (left) coming.set(address, left); else coming.delete(address);
    fill();
  }
}

setInterval(() => {
  const now = Date.now();
  for (const s of sessions.values()) if (now - s.used > IDLE || now - s.began > LONGEST || s.sent > SENT_EACH || taken(s) > MEMORY_EACH) end(s);
}, 5_000).unref();

/** One folder of the sample, in the picker's shape. */
async function pick(session, folder) {
  const ask = (path) => fetch(`http://127.0.0.1:${session.port}${path}`).then((r) => (r.ok ? r.json() : null), () => null);
  const at = folder && !folder.endsWith("\\") ? `${folder}\\` : folder;
  const folders = at
    ? ((await ask(`/api/excluded/list?path=${encodeURIComponent(folder)}`))?.items ?? []).filter((i) => i.is_dir).map((i) => ({ name: i.name, path: at + i.name }))
    : ((await ask("/api/excluded/drives"))?.drives ?? []).map((d) => ({ name: d.path.replace(/\\$/, ""), path: d.path }));
  const up = /^[A-Za-z]:\\?$/.test(folder) ? "" : folder.replace(/\\$/, "").replace(/\\[^\\]*$/, "").replace(/^([A-Za-z]:)$/, "$1\\");
  return { path: folder, parent: up, folders: folders.sort((a, b) => a.name.localeCompare(b.name)), truncated: false };
}

const cookieOf = (req) => /(?:^|;\s*)kl_demo=([\w-]+)/.exec(req.headers.cookie ?? "")?.[1];
function answer(res, status, type, body, headers = {}) {
  res.writeHead(status, { "content-type": type, "cache-control": "no-store", "x-robots-tag": "noindex", ...headers });
  res.end(body);
}
const refuse = (res) => answer(res, 409, "application/json", JSON.stringify({ detail: REFUSED }));

const OWN = { "/demo-clock.js": ["clock.js", "text/javascript"], "/demo-bar.js": ["bar.js", "text/javascript"], "/demo-bar.css": ["bar.css", "text/css"] };
const own = (name) => readFileSync(join(HERE, name), "utf8").replaceAll("{{NOW}}", NOW);

function body(req) {
  return new Promise((done, failed) => {
    const parts = [];
    let size = 0;
    req.on("data", (p) => { size += p.length; if (size > LARGEST_BODY) { failed(new Error("too large")); req.destroy(); } else parts.push(p); });
    req.on("end", () => done(Buffer.concat(parts)));
    req.on("error", failed);
  });
}

/** The settings of a visitor's own copy, without those that reach further than the page. */
function onlyLooks(sent) {
  const asked = JSON.parse(sent.toString("utf8") || "{}");
  const kept = Object.fromEntries(Object.entries(asked.kopialens ?? {}).filter(([name]) => LOOKS.test(name)));
  const rest = typeof asked.last_repo === "string" ? { last_repo: asked.last_repo } : {};
  return Buffer.from(JSON.stringify({ ...rest, kopialens: kept }));
}

function pass(req, res, session, path, sent) {
  const isPage = req.method === "GET" && (req.headers.accept ?? "").includes("text/html");
  const headers = { ...req.headers, host: `127.0.0.1:${session.port}` };
  for (const name of ["cookie", "origin", "referer", "x-forwarded-for", "x-forwarded-host", "x-forwarded-proto", "x-real-ip", "forwarded", "authorization", "content-length", "connection"]) delete headers[name];
  if (isPage) headers["accept-encoding"] = "identity";
  if (sent) headers["content-length"] = sent.length;
  session.open++;
  res.once("close", () => { session.open--; });
  const on = http.request({ host: "127.0.0.1", port: session.port, method: req.method, path, headers }, (got) => {
    got.on("data", (p) => { session.sent += p.length; });
    const out = { ...got.headers, "x-robots-tag": "noindex", "content-security-policy": `frame-ancestors 'self' ${PARENTS}` };
    delete out["set-cookie"];
    delete out["x-frame-options"];
    if (!isPage || !(got.headers["content-type"] ?? "").includes("text/html")) {
      res.writeHead(got.statusCode, out);
      got.pipe(res);
      return;
    }
    const parts = [];
    got.on("data", (p) => parts.push(p));
    got.on("end", () => {
      const html = Buffer.concat(parts).toString("utf8").replace(/<head([^>]*)>/i, `<head$1><script src="/demo-clock.js"></script>`);
      delete out["content-length"];
      delete out.etag;
      res.writeHead(got.statusCode, { ...out, "cache-control": "no-store" });
      res.end(html);
    });
  });
  on.on("error", () => { if (!res.headersSent) answer(res, 502, "text/plain", "The demo has ended. Reload the page to start again."); else res.destroy(); });
  res.on("close", () => on.destroy());
  on.end(sent);
}

const server = http.createServer({ connectionsCheckingInterval: 5_000 }, async (req, res) => {
  try {
    const asked = new URL(req.url, "http://demo");
    const path = asked.pathname;
    // What is checked here is what the server gets, not what was written
    const whole = path + asked.search;
    if (path === "/healthz") return answer(res, 200, "application/json", JSON.stringify({ ok: true, visitors: sessions.size }));
    if (OWN[path]) return answer(res, 200, OWN[path][1], own(OWN[path][0]), { "cache-control": "public, max-age=600" });
    if (path === "/robots.txt") return answer(res, 200, "text/plain", "User-agent: *\nDisallow: /\n");
    // The bar needs no server, so whoever only looks at the address starts none
    if (path === "/") return answer(res, 200, "text/html; charset=utf-8", own("index.html"));
    let session = sessions.get(cookieOf(req));
    const isPage = req.method === "GET" && (req.headers.accept ?? "").includes("text/html");
    if (!session) {
      if (!isPage || !/^\/next(\/|$)/.test(path)) return answer(res, 410, "application/json", JSON.stringify({ detail: "This demo has ended. Reload the page to start again." }));
      session = await enter(addressOf(req));
      if (!session) return answer(res, 503, "text/html; charset=utf-8", own("busy.html"), { "retry-after": "60" });
      res.setHeader("set-cookie", `${COOKIE}=${session.id}; Path=/; HttpOnly; SameSite=Lax${(req.headers["x-forwarded-proto"] ?? "").includes("https") ? "; Secure" : ""}`);
    }
    session.used = Date.now();
    if (session.open >= AT_ONCE) return answer(res, 429, "application/json", JSON.stringify({ detail: "That was a lot at once. Try again in a moment." }), { "retry-after": "2" });
    if (req.method === "GET" && path === PICKER) return answer(res, 200, "application/json", JSON.stringify(await pick(session, asked.searchParams.get("path") ?? "")));
    if (req.method === "GET" || req.method === "HEAD") return READS.some((r) => r.test(path)) ? pass(req, res, session, whole) : refuse(res);
    if (req.method !== "POST" || !WRITES.some((r) => r.test(path))) return refuse(res);
    const sent = await body(req);
    return pass(req, res, session, whole, path === "/api/settings" ? onlyLooks(sent) : sent);
  } catch (e) {
    log("a request failed:", e.message);
    if (!res.headersSent) answer(res, 500, "text/plain", "Something went wrong in the demo. Reload the page to start again.");
  }
});

for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => {
  isEnding = true;
  for (const s of [...sessions.values(), ...spares]) { s.child.kill(); }
  setTimeout(() => process.exit(0), 300);
});
rmSync(WORK, { recursive: true, force: true });
mkdirSync(WORK, { recursive: true });
copied(DATA, FIRST);
if (!existsSync(SERVER)) throw new Error(`${SERVER} isn't there`);
// Slow or idle connections are let go
Object.assign(server, { headersTimeout: 15_000, requestTimeout: 30_000, maxConnections: 600 });
server.listen(PORT, env("HOST", "127.0.0.1"), () => { log(`the demo is at http://127.0.0.1:${PORT}`); fill(); });
