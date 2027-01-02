// The online demo. Everybody who looks around shares one KopiaLens server on invented data; whoever runs an action gets a server
// of their own, on a copy of the same data, so nobody sees what somebody else did. How the page looks is kept here for each visitor.
// What the pages ask first was recorded and comes with the page (ready.js), so most clicks need no server at all.
//
//   DEMO_DATA=<data folder> DEMO_SERVER=<kopialens-server> DEMO_UI=<frontend-v2/dist> node gateway.mjs
//
// The servers listen on this machine only. What a demo can't need, or what would reach outside of it, is refused here,
// so the app itself has no code for it. No packages are needed.
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, copyFileSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { tmpdir } from "node:os";
import { dirname, extname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { STOPS } from "./stops.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const env = (name, usual) => process.env[name] || usual;
const PORT = Number(env("PORT", "7850"));
const DATA = env("DEMO_DATA", "/demo/data");
const SERVER = env("DEMO_SERVER", "/app/kopialens-server");
const UI = env("DEMO_UI", "/app/ui");
const DOCS = env("DEMO_DOCS", "");
const ICONS = env("DEMO_ICONS", "/app/static/vendor/icons");
/** What record.mjs wrote. Without it, the pages ask the server for everything. */
const ANSWERS = env("DEMO_ANSWERS", "/demo/answers");
const WORK = env("DEMO_WORK", join(tmpdir(), "kopialens-demo"));
/** One copy beside the visitors' folders, so that they can share its large tables wherever the data comes from. */
const FIRST = join(WORK, "first");
/** Where the page with the bar may be embedded, besides here. */
const PARENTS = env("DEMO_PARENTS", "https://kopialens.com https://www.kopialens.com");
const MOST = Number(env("DEMO_SESSIONS", "200"));
/** Visits one address may have at the same time. */
const MOST_EACH = Number(env("DEMO_SESSIONS_EACH", "20"));
/** What one address may load in an hour without a visit: pages, files, and recorded answers, in megabytes. */
const LOOKED_EACH = Number(env("DEMO_LOOKED_EACH", "300")) * 1e6;
/** Servers of visitors' own at the same time, and for one address. */
const MOST_OWN = Number(env("DEMO_OWN", "3"));
const MOST_OWN_EACH = Number(env("DEMO_OWN_EACH", "1"));
/** Whoever hasn't clicked for this long gives their server up when somebody else needs the place. */
const GIVES_WAY = Number(env("DEMO_OWN_GIVES_WAY_SECONDS", "60")) * 1000;
/** The header a proxy in front puts the visitor's address in, such as cf-connecting-ip. Without one it is the connection's own. */
const ADDRESS = env("DEMO_ADDRESS_HEADER", "").toLowerCase();
/** What a server may take, and what may be sent to one visitor, in megabytes. */
const MEMORY_EACH = Number(env("DEMO_MEMORY_EACH", "300"));
const SENT_EACH = Number(env("DEMO_SENT_EACH", "250")) * 1e6;
/** Requests of one visitor that are answered at the same time. */
const AT_ONCE = 48;
/** Requests a visitor may make: this many together, and this many a second after that. */
const [BURST, A_SECOND] = [500, 40];
const IDLE = Number(env("DEMO_IDLE_MINUTES", "10")) * 60_000;
/** A server of a visitor's own ends after this long without a click, even while the page is open. */
const IDLE_OWN = Number(env("DEMO_OWN_IDLE_MINUTES", "4")) * 60_000;
const LONGEST = Number(env("DEMO_LONGEST_MINUTES", "90")) * 60_000;
const COOKIE = "kl_demo";
const LARGEST_BODY = 1 << 20;
/** What is kept of a visitor's looks and tables, in characters. */
const LARGEST_LOOKS = 64 << 10;
const LARGE = 64 << 10;
const NOW = JSON.parse(readFileSync(join(DATA, "demo.json"), "utf8")).now;

const REFUSED = "This is switched off in the online demo. It works in the app you download.";
const BUSY = "Many people are trying actions right now. Please try again in a few minutes. You can keep looking around.";
/** Questions that are sent like a write, because they are long. They change nothing, so the shared server answers them. */
const ASKS = [
  /^\/api\/actions\/(batch-detail|remove-bat|remove-list|snapshot-delete|remove-detail|remove-plan)$/, /^\/api\/excluded\/include-plan$/, /^\/api\/newsnap\/measure$/, /^\/api\/restore\/plan$/,
  /^\/api\/policies\/(resolve|multi-plan|diff|price|preview|exclusion-targets|exclusion-variants|retention-effect)$/, /^\/api\/delete\/(plan|stats)$/,
  /^\/api\/simulate(\/all)?$/, /^\/api\/prune\/(plan|price)$/, /^\/api\/folder\/detail$/, /^\/api\/search\/(folder-versions|folder-values|versions)$/,
  /^\/api\/tree\/holders$/, /^\/api\/backblaze\/exclusions\/generate$/,
];
/** Actions. They are played, and leave their traces (jobs, tasks, new policies) in the visitor's own copy. */
const ACTIONS = [
  /^\/api\/jobs\/(start|stop)$/, /^\/api\/tasks\/cancel$/, /^\/api\/index\/(pause|resume|build|stop)$/, /^\/api\/snapshots\/set-reclaim$/, /^\/api\/drives\/missing\/aside$/,
  /^\/api\/recoveries\/[\w-]+$/, /^\/api\/policies\/save$/,
];
/** What the page notes by itself. Without a server of the visitor's own it is answered here, and forgotten. */
const NOTED = [/^\/api\/help\/changes\/seen$/, /^\/api\/onboarding\/(dismiss|close|finish)$/, /^\/api\/drives\/presence$/, /^\/api\/snapshots\/(analyze|analyze-all)$/];
/** What an open page asks again and again without anybody's doing. */
const POLLS = /^\/api\/(engine\/(status|alerts)|client|jobs\/(list|status)|index\/(status|pending|freshness|notices|log)|snapshots\/analyze-status|tasks|write-mode|approvals|app\/host)$/;
/** Every read that is let through: what the sample can answer. What looks at the computer it runs on isn't here. */
const READS = [
  /^\/static\//, /^\/(favicon\.ico|favicon\.svg|manifest\.webmanifest|health)$/,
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
/** What takes a server real work. Only a few of these run at the same time, so that nobody can keep everybody's server busy. */
const HEAVY = /^\/api\/(search|churn|simulate|stats|prune|backblaze\/(search|export|group-by-folder|churn)|drives\/(differences|files|lost)|snapshots\/diff|folder\/summary)(\/|$)/;
const [HEAVY_AT_ONCE, HEAVY_EACH, LINE] = [4, 6, 40];
/** Rows one answer may have: as many as the app itself ever asks for. */
const MOST_ROWS = 1000;
/** The folder picker looks at the computer; here it gets the sample's folders. */
const PICKER = "/api/actions/folders";
/** Settings that only change how the page looks and sorts. */
const LOOKS = /^(theme|themes?_\w+|accent\w*|density\w*|number_style|byte_units|date_style|clock|time_format|tab_order|file_icons|page_size|start_page|search_\w+|churn_\w+|group_depth\w*|\w+_by_repo|policy_\w+|header_\w+|dashboard_\w+|overview\w*|show_\w+|bz_churn_\w+|bz_queue_\w+|task_view|ask_snapshot_now|restore_open|page_address|folder_picker)$/;

/** Visitors by the name in their cookie. `own` is the server of their own, while they have one. */
const visitors = new Map();
/** Everybody's server, and the promise of it while it starts. */
let shared = null;
let reviving = null;
/** Servers of visitors' own that are about to start: they count before they answer. */
let starting = 0;
let isEnding = false;
const log = (...words) => console.log(new Date().toISOString().slice(0, 19), ...words);

/** A server's folder. Large tables and Backblaze's own lists are never changed in place, so all copies share them. */
function copied(from, to) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const [source, target] = [join(from, entry.name), join(to, entry.name)];
    if (entry.isDirectory()) copied(source, target);
    else if (/\.(parquet|dat)$/.test(entry.name) && statSync(source).size > LARGE) { try { linkSync(source, target); } catch { copyFileSync(source, target); } }
    else copyFileSync(source, target);
  }
}

const freePort = () => new Promise((done, failed) => {
  const probe = net.createServer().once("error", failed).listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); });
});

/** Starts a server on a fresh copy of the sample. */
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
  const made = { folder, port, child };
  child.on("exit", () => end(made));
  child.on("error", (e) => { log("a server didn't start:", e.message); end(made); });
  for (let i = 0; i < 300; i++) {
    if (child.exitCode !== null) throw new Error("the server ended at its start");
    if (await fetch(`http://127.0.0.1:${port}/health`).then((r) => r.ok, () => false)) {
      // Its first comparison of the drives takes a moment, so it is made before somebody waits for it
      fetch(`http://127.0.0.1:${port}/api/drives/sums`).catch(() => {});
      return made;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
  end(made);
  throw new Error("the server didn't answer");
}

function end(made) {
  if (made.isOver) return;
  made.isOver = true;
  for (const v of visitors.values()) if (v.own === made) v.own = null;
  made.child.kill();
  setTimeout(() => rmSync(made.folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }), 500).unref();
}

/** Everybody's server. It starts again if it ended. */
async function everybodys() {
  if (shared && !shared.isOver) return shared;
  if (isEnding) throw new Error("the demo is ending");
  reviving ??= begin().then((made) => (shared = made)).finally(() => { reviving = null; });
  return reviving;
}
/** A server that has grown too large makes room for a new one; who is reading from it finishes first. */
async function renew() {
  const old = shared;
  if (!old || old.isOver || reviving || taken(old) <= MEMORY_EACH) return;
  log("everybody's server is renewed");
  reviving = begin().then((made) => { setTimeout(() => end(old), 20_000).unref(); return (shared = made); }).finally(() => { reviving = null; });
  await reviving.catch((e) => log("it couldn't be renewed:", e.message));
}

const number = (file) => { try { return Number(readFileSync(file, "utf8")); } catch { return NaN; } };
/** Whether the container has memory for one more server. Without a limit there is nothing to compare, and the count decides. */
function hasMemory() {
  const [most, all] = [number("/sys/fs/cgroup/memory.max"), number("/sys/fs/cgroup/memory.current")];
  if (!(most > 0 && all > 0)) return true;
  // Files that were read and could be dropped again don't count
  let spare = 0;
  try { spare = Number(/^inactive_file (\d+)/m.exec(readFileSync("/sys/fs/cgroup/memory.stat", "utf8"))?.[1] ?? 0); } catch { /* then all of it counts */ }
  return all - spare + 100e6 < most * 0.94;
}
/** What a server takes, in megabytes (on Linux). */
const taken = (made) => { try { return Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${made.child.pid}/status`, "utf8"))?.[1] ?? 0) / 1024; } catch { return 0; } };

const addressOf = (req) => String((ADDRESS && req.headers[ADDRESS]) || req.socket.remoteAddress || "").slice(0, 64);

const theirsOf = (address) => [...visitors.values()].filter((v) => v.address === address);

function enter(address) {
  if (visitors.size >= MOST || theirsOf(address).length >= MOST_EACH) return null;
  const now = Date.now();
  const visitor = { id: randomBytes(18).toString("base64url"), address, began: now, used: now, acted: now, open: 0, sent: 0, left: BURST, counted: now, looks: {}, tables: {}, repo: null, own: null, moving: null };
  visitors.set(visitor.id, visitor);
  log(`visitors: ${visitors.size}`);
  return visitor;
}

function leave(visitor) {
  visitors.delete(visitor.id);
  if (visitor.own) end(visitor.own);
}

/** Whether a visitor may ask once more now. */
function mayAsk(v) {
  const now = Date.now();
  v.left = Math.min(BURST, v.left + ((now - v.counted) / 1000) * A_SECOND);
  v.counted = now;
  if (v.left < 1) return false;
  v.left -= 1;
  return true;
}

let heavyNow = 0;
const line = [];
/** A turn for heavy work: a promise of it, or null when the visitor has enough under way or the line is full. Call `done` after it. */
function turn(visitor) {
  if ((visitor.heavy ?? 0) >= HEAVY_EACH || line.length >= LINE) return null;
  visitor.heavy = (visitor.heavy ?? 0) + 1;
  if (heavyNow < HEAVY_AT_ONCE) { heavyNow++; return Promise.resolve(); }
  return new Promise((go) => line.push(go));
}
function done(visitor) {
  visitor.heavy--;
  const next = line.shift();
  if (next) next(); else heavyNow--;
}

const hasRoom = () => [...visitors.values()].filter((v) => v.own).length + starting < MOST_OWN && hasMemory();
/** Ends the server of whoever has been quiet the longest, if that is long enough. */
function makeWay(among) {
  const quiet = among.filter((v) => v.own && Date.now() - v.acted > GIVES_WAY).sort((a, b) => a.acted - b.acted)[0];
  if (quiet) end(quiet.own);
  return !!quiet;
}

/** Gives a visitor a server of their own, with the looks they have chosen. Null when there is no room for one. */
function move(visitor) {
  if (visitor.own) return visitor.own;
  visitor.moving ??= (async () => {
    const others = theirsOf(visitor.address).filter((v) => v !== visitor && (v.own || v.moving));
    if (others.length >= MOST_OWN_EACH && !makeWay(others)) return null;
    // An ended server needs a moment to give its memory back
    if (!hasRoom() && makeWay([...visitors.values()])) await new Promise((r) => setTimeout(r, 400));
    if (!hasRoom()) return null;
    starting++;
    try {
      const made = await begin();
      const send = (path, body) => fetch(`http://127.0.0.1:${made.port}${path}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) }).catch(() => {});
      await send("/api/settings", { kopialens: visitor.looks, ...(visitor.repo && { last_repo: visitor.repo }) });
      for (const [id, config] of Object.entries(visitor.tables)) await send("/api/settings/table", { id, config });
      // Who left in the meantime needs none
      if (!visitors.has(visitor.id)) { end(made); return null; }
      visitor.own = made;
      visitor.acted = Date.now();
      log(`servers of their own: ${[...visitors.values()].filter((v) => v.own).length}`);
      return made;
    } finally { starting--; }
  })().finally(() => { visitor.moving = null; });
  return visitor.moving;
}

setInterval(() => {
  const now = Date.now();
  for (const v of visitors.values()) {
    if (now - v.used > IDLE || now - v.began > LONGEST || v.sent > SENT_EACH) leave(v);
    else if (v.own && (now - v.acted > IDLE_OWN || taken(v.own) > MEMORY_EACH)) end(v.own);
  }
  for (const [address, looker] of lookers) if (now - looker.since > 3_600_000) lookers.delete(address);
  void renew();
}, 5_000).unref();

/** One folder of the sample, in the picker's shape. */
async function pick(made, folder) {
  const ask = (path) => fetch(`http://127.0.0.1:${made.port}${path}`).then((r) => (r.ok ? r.json() : null), () => null);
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
const json = (res, body, status = 200) => answer(res, status, "application/json", JSON.stringify(body));
const refuse = (res) => json(res, { detail: REFUSED }, 409);

const TYPES = { ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png", ".ico": "image/x-icon", ".woff2": "font/woff2", ".webmanifest": "application/manifest+json", ".html": "text/html; charset=utf-8" };
/** Every file that may be sent, by its address. An address that isn't in here is no file, whatever is written in it. */
const files = new Map();
function shelve(address, folder) {
  if (!existsSync(folder)) return;
  for (const entry of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    const file = join(entry.parentPath, entry.name);
    if (entry.isFile() && TYPES[extname(entry.name)]) files.set(address + relative(folder, file).replaceAll("\\", "/"), file);
  }
}
/** The recorded answers, under names that change with what is in them. */
const recorded = {};
for (const name of ["first", "rest"]) {
  const file = join(ANSWERS, `${name}.json`);
  if (!existsSync(file)) continue;
  recorded[name] = `/demo-answers/${name}-${createHash("sha256").update(readFileSync(file)).digest("hex").slice(0, 12)}.json`;
  files.set(recorded[name], file);
}
shelve("/assets/", join(UI, "assets"));
shelve("/static/vendor/icons/", ICONS);

/** What the app's page will ask for first: the front page fetches it while that page is still on its way. */
const early = () => {
  const page = join(ANSWERS, "page.html");
  const asked = existsSync(page) ? [...readFileSync(page, "utf8").matchAll(/<(?:script|link)[^>]* (?:src|href)="(\/assets\/index-[\w-]+\.(?:js|css))"/g)].map((m) => m[1]) : [];
  return [...new Set(asked), recorded.first].filter(Boolean).map((a) => `<link rel="preload" as="fetch" href="${a}" crossorigin>`).join("");
};
/** The demo's own pages and scripts, with what they need to know written into them. */
const own = (name) => readFileSync(join(HERE, name), "utf8").replace(/\{\{([\w.]+)\}\}/g, (_, what) => ({
  NOW, EARLY: early(), STOPS: JSON.stringify(STOPS), READY: JSON.stringify({ ...recorded, actions: ACTIONS.map((a) => a.source), minutes: LONGEST / 60_000 }),
})[what] ?? own(what));

/** What each address looked at without a visit. */
const lookers = new Map();
function lookerOf(address) {
  let looker = lookers.get(address);
  if (!looker) lookers.set(address, looker = { left: BURST, counted: Date.now(), since: Date.now(), sent: 0 });
  return looker;
}
function sendFile(req, res, file, looker) {
  const small = `${file}.br`;
  const isSmall = /\bbr\b/.test(req.headers["accept-encoding"] ?? "") && existsSync(small);
  const content = readFileSync(isSmall ? small : file);
  looker.sent += content.length;
  res.writeHead(200, { "content-type": TYPES[extname(file)], "content-length": content.length, "cache-control": "public, max-age=31536000, immutable", vary: "accept-encoding", "x-content-type-options": "nosniff", "x-robots-tag": "noindex", ...(isSmall && { "content-encoding": "br" }) });
  res.end(req.method === "HEAD" ? undefined : content);
}

/** The app's page as the server writes it: recorded, or asked for once. */
let bare = existsSync(join(ANSWERS, "page.html")) ? Promise.resolve(readFileSync(join(ANSWERS, "page.html"), "utf8")) : null;
const appPage = () => (bare ??= everybodys().then(({ port }) => fetch(`http://127.0.0.1:${port}/next/1/dashboard`, { headers: { accept: "text/html" }, redirect: "error" })).then((r) => r.text()).catch((e) => { bare = null; throw e; }));
async function sendPage(req, res, visitor, looker) {
  const html = await appPage();
  const isBare = req.headers["x-demo-bare"] === "1";
  const whole = isBare ? html : painted(html, visitor?.looks ?? {}).replace(/<head([^>]*)>/i, (head) => `${head}<script>${own("clock.js")}</script><script>${own("ready.js")}</script>`);
  looker.sent += whole.length;
  answer(res, 200, "text/html; charset=utf-8", whole, { "content-security-policy": `frame-ancestors 'self' ${PARENTS}`, "x-content-type-options": "nosniff", "referrer-policy": "same-origin", "permissions-policy": "camera=(), microphone=(), geolocation=(), payment=(), usb=()" });
}

function body(req) {
  return new Promise((done, failed) => {
    const parts = [];
    let size = 0;
    req.on("data", (p) => { size += p.length; if (size > LARGEST_BODY) { failed(new Error("too large")); req.destroy(); } else parts.push(p); });
    req.on("end", () => done(Buffer.concat(parts)));
    req.on("error", failed);
  });
}

/** The settings a visitor sent, without those that reach further than the page. */
function onlyLooks(sent) {
  const asked = JSON.parse(sent.toString("utf8") || "{}");
  const kept = Object.fromEntries(Object.entries(asked?.kopialens ?? {}).filter(([name]) => LOOKS.test(name)));
  return { kopialens: kept, ...(typeof asked?.last_repo === "string" && asked.last_repo.length < 40 && { last_repo: asked.last_repo }) };
}

/** What the shared server says about the settings, with a visitor's own on top. */
const withLooks = (settings, v) => ({ ...settings, ...(v.repo && { last_repo: v.repo }), kopialens: { ...settings?.kopialens, ...v.looks } });
const askShared = async (path) => { const { port } = await everybodys(); return (await fetch(`http://127.0.0.1:${port}${path}`)).json(); };
/** Keeps what a visitor chose, as long as it stays small. */
function keep(visitor, name, more) {
  const next = { ...visitor[name], ...more };
  if (JSON.stringify(next).length > LARGEST_LOOKS) return false;
  visitor[name] = next;
  return true;
}
/** The looks the server writes into the page itself, so that it is painted right from the start. */
function painted(html, looks) {
  const written = { theme: "theme", density: "density", font: "font", sort_arrows: "sortarrows", file_icons: "fileicons" };
  for (const [name, attribute] of Object.entries(written)) {
    if (/^[a-z0-9-]{1,24}$/.test(String(looks[name] ?? ""))) html = html.replace(new RegExp(`(<html[^>]* data-${attribute}=")[^"]*`), `$1${looks[name]}`);
  }
  return html;
}

/** Answers what is kept for a visitor without a server of their own. False when it isn't such a request. */
async function kept(req, res, visitor, path, sent) {
  if (req.method === "GET" && path === "/api/repos") {
    const all = await askShared("/api/repos");
    return json(res, { ...all, settings: withLooks(all.settings, visitor) }), true;
  }
  if (req.method === "GET" && path === "/api/settings/tables") return json(res, { ...await askShared(path), ...visitor.tables }), true;
  if (req.method !== "POST") return false;
  if (path === "/api/settings") {
    const { kopialens, last_repo } = onlyLooks(sent);
    if (!keep(visitor, "looks", kopialens)) return json(res, { detail: "That is more than the demo can keep." }, 413), true;
    visitor.repo = last_repo ?? visitor.repo;
    return json(res, withLooks((await askShared("/api/repos")).settings, visitor)), true;
  }
  if (path === "/api/settings/table") {
    const { id, config } = JSON.parse(sent.toString("utf8") || "{}") ?? {};
    if (typeof id !== "string" || !/^[\w:.-]{1,80}$/.test(id)) return json(res, { detail: "Unknown table." }, 400), true;
    if (!keep(visitor, "tables", { [id]: config ?? null })) return json(res, { detail: "That is more than the demo can keep." }, 413), true;
    return json(res, { ok: true }), true;
  }
  if (NOTED.some((r) => r.test(path))) return json(res, { ok: true }), true;
  return false;
}

function pass(req, res, visitor, made, path, sent, isAgain = false) {
  const headers = { ...req.headers, host: `127.0.0.1:${made.port}` };
  for (const name of ["cookie", "origin", "referer", "x-forwarded-for", "x-forwarded-host", "x-forwarded-proto", "x-real-ip", "forwarded", "authorization", "content-length", "connection"]) delete headers[name];
  if (sent) headers["content-length"] = sent.length;
  visitor.open++;
  res.once("close", () => { visitor.open--; });
  const on = http.request({ host: "127.0.0.1", port: made.port, method: req.method, path, headers }, (got) => {
    got.on("data", (p) => { visitor.sent += p.length; });
    const out = { ...got.headers, "x-robots-tag": "noindex", "content-security-policy": `frame-ancestors 'self' ${PARENTS}` };
    delete out["set-cookie"];
    delete out["x-frame-options"];
    res.writeHead(got.statusCode, out);
    got.pipe(res);
  });
  on.on("error", () => {
    // Everybody's server may just have ended. It starts again at once, and a question can be asked twice
    if (!res.headersSent && !res.destroyed && !isAgain && made !== visitor.own) return void everybodys().then((next) => pass(req, res, visitor, next, path, sent, true), () => res.destroy());
    if (!res.headersSent) answer(res, 502, "text/plain", "The demo has ended. Reload the page to start again."); else res.destroy();
  });
  res.on("close", () => on.destroy());
  on.end(sent);
}

const server = http.createServer({ connectionsCheckingInterval: 5_000 }, async (req, res) => {
  try {
    const asked = new URL(req.url, "http://demo");
    const path = asked.pathname;
    if (Number(asked.searchParams.get("limit")) > MOST_ROWS) asked.searchParams.set("limit", String(MOST_ROWS));
    // What is checked here is what the server gets, not what was written
    const whole = path + asked.search;
    if (path === "/healthz") return answer(res, 200, "application/json", JSON.stringify({ ok: true, visitors: visitors.size, own: [...visitors.values()].filter((v) => v.own).length }));
    if (path === "/robots.txt") return answer(res, 200, "text/plain", "User-agent: *\nDisallow: /\n");
    let visitor = visitors.get(cookieOf(req));
    const isPage = (req.method === "GET" || req.method === "HEAD") && (path === "/" || /^\/next(\/|$)/.test(path));
    const file = (req.method === "GET" || req.method === "HEAD") && files.get(path);
    if (isPage || file || path === "/demo-enter") {
      // Pages and files need no visit, so whoever only looks at the address starts nothing. An address can't load them without end, though
      const looker = lookerOf(addressOf(req));
      if (!mayAsk(looker) || looker.sent > LOOKED_EACH) return answer(res, 429, "text/html; charset=utf-8", own("busy.html"), { "retry-after": "60" });
      if (file) return sendFile(req, res, file, looker);
      if (path === "/") return answer(res, 200, "text/html; charset=utf-8", own("index.html"));
      if (isPage) return await sendPage(req, res, visitor, looker);
      if (req.method !== "POST") return refuse(res);
      if (visitor) return answer(res, 204, "text/plain", "");
      visitor = enter(addressOf(req));
      if (!visitor) return json(res, { detail: BUSY }, 503);
      return answer(res, 204, "text/plain", "", { "set-cookie": `${COOKIE}=${visitor.id}; Path=/; HttpOnly; SameSite=Lax${(req.headers["x-forwarded-proto"] ?? "").includes("https") ? "; Secure" : ""}` });
    }
    if (!visitor) return answer(res, 410, "application/json", JSON.stringify({ detail: "This demo has ended. Reload the page to start again." }));
    visitor.used = Date.now();
    if (!POLLS.test(path)) visitor.acted = visitor.used;
    if (visitor.open >= AT_ONCE || !mayAsk(visitor)) return answer(res, 429, "application/json", JSON.stringify({ detail: "That was a lot at once. Try again in a moment." }), { "retry-after": "2" });
    const isRead = req.method === "GET" || req.method === "HEAD";
    const isAction = req.method === "POST" && ACTIONS.some((r) => r.test(path));
    const isSetting = path === "/api/settings" || path === "/api/settings/table";
    const isKnown = isRead ? path === PICKER || READS.some((r) => r.test(path)) : req.method === "POST" && (isAction || isSetting || [...ASKS, ...NOTED].some((r) => r.test(path)));
    if (!isKnown) return refuse(res);
    const sent = isRead ? undefined : await body(req);
    if (isAction && !(await move(visitor))) return json(res, { detail: BUSY }, 409);
    if (isRead && path === PICKER) return json(res, await pick(visitor.own ?? await everybodys(), asked.searchParams.get("path") ?? ""));
    if (!visitor.own && await kept(req, res, visitor, path, sent)) return;
    if (visitor.own && path === "/api/settings") {
      // Kept here as well, for when this server has ended
      const looks = onlyLooks(sent);
      keep(visitor, "looks", looks.kopialens);
      return pass(req, res, visitor, visitor.own, whole, Buffer.from(JSON.stringify(looks)));
    }
    if (HEAVY.test(path)) {
      const mine = turn(visitor);
      if (!mine) return json(res, { detail: "That was a lot at once. Try again in a moment." }, 429);
      let isDone = false;
      const over = () => { if (!isDone) { isDone = true; done(visitor); } };
      await mine;
      // Who left while waiting in the line gives the turn to the next
      if (res.destroyed) return over();
      res.once("close", over);
    }
    return pass(req, res, visitor, visitor.own ?? await everybodys(), whole, sent);
  } catch (e) {
    log("a request failed:", e.message);
    if (!res.headersSent) answer(res, 500, "text/plain", "Something went wrong in the demo. Reload the page to start again.");
  }
});

for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => {
  isEnding = true;
  for (const v of visitors.values()) v.own?.child.kill();
  shared?.child.kill();
  setTimeout(() => process.exit(0), 300);
});
rmSync(WORK, { recursive: true, force: true });
mkdirSync(WORK, { recursive: true });
copied(DATA, FIRST);
if (!existsSync(SERVER)) throw new Error(`${SERVER} isn't there`);
// Slow or idle connections are let go
Object.assign(server, { headersTimeout: 15_000, requestTimeout: 30_000, maxConnections: 1000 });
server.listen(PORT, env("HOST", "127.0.0.1"), () => { log(`the demo is at http://127.0.0.1:${PORT}`); everybodys().catch((e) => log("no server:", e.message)); });
