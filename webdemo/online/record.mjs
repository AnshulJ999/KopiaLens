// Records what the pages ask while nobody has done anything yet, so that the gateway can send it along with the page (ready.js).
//
//   node record.mjs <address of a demo that has just started> <folder to write> [folder of the playwright package]
//
// Ask the finished container, never a KopiaLens on your own computer: an answer may name the machine it comes from.
// Writes page.html, first.json (what the first screen needs), and rest.json. An answer that isn't there is simply asked for.
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const [base, out, from = process.cwd()] = process.argv.slice(2);
const { chromium } = createRequire(join(from, "package.json"))("playwright");
mkdirSync(out, { recursive: true });
const { STOPS } = await import("./stops.mjs");

// What a visitor does or chooses isn't everybody's
const NOT = /^(POST|PUT|PATCH|DELETE) \/api\/(settings|jobs|tasks|index|snapshots\/(set-reclaim|analyze)|drives|onboarding|help|recoveries|policies\/save)/;
const LARGEST = 1 << 20;
const browser = await chromium.launch();

/** Everything that a walk through some pages asks. */
async function walk(name, pages, size = { width: 1552, height: 970 }) {
  const context = await browser.newContext({ viewport: size });
  const page = await context.newPage();
  const heard = new Map();
  const waiting = new Set();
  page.on("request", (r) => { if (new URL(r.url()).pathname.startsWith("/api/")) waiting.add(r); });
  page.on("requestfailed", (r) => waiting.delete(r));
  page.on("response", async (got) => {
    const asked = got.request();
    const address = new URL(got.url());
    if (got.status() !== 200) waiting.delete(asked);
    if (!address.pathname.startsWith("/api/") || got.status() !== 200) return;
    const key = `${asked.method()} ${address.pathname}${address.search}${asked.postData() ? ` ${asked.postData()}` : ""}`;
    const text = await got.text().catch(() => null);
    if (text !== null && !NOT.test(key) && text.length < LARGEST && !heard.has(key)) heard.set(key, text);
    waiting.delete(asked);
  });
  const settled = async () => {
    let calm = 0;
    for (let i = 0; i < 120 && calm < 7; i++) { calm = waiting.size ? 0 : calm + 1; await page.waitForTimeout(100); }
  };
  await page.goto(`${base}/next/${pages[0]}`);
  await settled();
  const first = [...heard.keys()];
  for (const next of pages.slice(1)) {
    await page.evaluate((path) => window.kopialensDemo.go(path), `/next/${next}`);
    await settled();
  }
  await context.close();
  console.log(`${name}: ${heard.size} answers`);
  return { heard, first };
}

const TABS = ["sources", "snapshots", "tree", "search", "churn", "excluded", "repository", "policies", "tools", "tasks", "logs"];
const [main, ...others] = await Promise.all([
  walk("the tour", [...new Set(STOPS.flatMap((s) => [s.to, ...(s.tries ?? []).map((t) => t.to)]))]),
  walk("repository 1", ["1/dashboard", ...TABS.map((t) => `1/${t}`)]),
  walk("repository 2", ["2/dashboard", ...TABS.slice(0, 8).map((t) => `2/${t}`)]),
  walk("repository 3", ["3/dashboard", ...TABS.slice(0, 8).map((t) => `3/${t}`)]),
  walk("Backblaze", ["bz/dashboard", ...["drives", "search", "tree", "excluded", "exclusions", "churn", "queue", "sessions", "health", "tools"].map((t) => `bz/${t}`)]),
  walk("a phone", ["1/dashboard", "1/snapshots", "1/tree", "1/search", "1/tasks"], { width: 390, height: 844 }),
]);
await browser.close();

const all = new Map([main, ...others].flatMap((w) => [...w.heard]).reverse());
const early = new Set(main.first);
const pick = (wanted) => Object.fromEntries([...all].filter(([key]) => early.has(key) === wanted).sort(([a], [b]) => (a < b ? -1 : 1)));
const [first, rest] = [pick(true), pick(false)];
writeFileSync(join(out, "first.json"), JSON.stringify({ answers: first, more: Object.keys(rest) }));
writeFileSync(join(out, "rest.json"), JSON.stringify({ answers: rest }));
writeFileSync(join(out, "page.html"), await (await fetch(`${base}/next/1/dashboard`, { headers: { accept: "text/html", "x-demo-bare": "1" } })).text());
console.log(`${Object.keys(first).length} with the page, ${Object.keys(rest).length} after it`);
