// Runs in the page before the app. Whoever only looks around gets the same answers as everybody else, so those come with the page,
// recorded (record.mjs), and a click needs no trip to the server. After an action all questions go to the visitor's own server.
(() => {
  const { first, rest, actions, minutes } = {{READY}};
  const real = window.fetch.bind(window);
  const acts = actions.map((a) => new RegExp(a));
  // Answers with the visitor's own choices in them
  const MINE = /^GET \/api\/(repos|settings\/tables)$/;
  const LOOKS = /^\/api\/settings(\/table)?$/;
  const LARGEST = 1 << 20;
  const MOST = 400;

  // What happened in this visit, also for a page that is opened anew
  const isNoted = (what) => { try { return Date.now() - Number(localStorage.getItem(`kl-demo-${what}`) ?? 0) < minutes * 60_000; } catch { return false; } };
  const note = (what) => { try { localStorage.setItem(`kl-demo-${what}`, String(Date.now())); } catch { /* then for this page only */ } };
  let isLive = isNoted("live");
  let hasLooks = isNoted("looks");

  const load = (address, priority) => (address ? real(address, { priority }).then((r) => (r.ok ? r.json() : {}), () => ({})) : Promise.resolve({}));
  const near = load(first, "high").then(({ answers = {}, more = [] }) => ({ answers, more: new Set(more) }));
  let far = null;
  const later = () => (far ??= near.then(() => load(rest, "low")).then(({ answers = {} }) => answers));
  const kept = new Map();

  async function find(key) {
    if (isLive || (hasLooks && MINE.test(key))) return null;
    const { answers, more } = await near;
    return answers[key] ?? kept.get(key) ?? (more.has(key) ? (await later())[key] : null) ?? null;
  }

  let entering = null;
  /** Begins a visit. Resolves to the refusal when there is no room. */
  const enter = () => (entering ??= real("/demo-enter", { method: "POST" }).then((r) => (r.ok ? null : r), () => null).finally(() => { entering = null; }));

  async function ask(address, init) {
    if (entering) await entering;
    const got = await real(address, init);
    if (got.status !== 410) return got;
    void got.body?.cancel();
    const refusal = await enter();
    return refusal ? refusal.clone() : real(address, init);
  }

  /** Jobs the visitor started, until they have ended: the bar above says something then. */
  const started = new Map();
  async function watch(path, body, got) {
    const said = await got.json().catch(() => null);
    if (path === "/api/jobs/start") {
      if (said?.job_id) started.set(said.job_id, body?.kind ?? said.kind ?? "");
      return;
    }
    for (const job of [said].flat()) {
      if (!job?.job_id || !started.has(job.job_id) || job.state === "running") continue;
      const kind = started.get(job.job_id) || job.kind;
      started.delete(job.job_id);
      if (job.state === "done" && window.parent !== window) window.parent.postMessage({ demo: "done", kind }, location.origin);
    }
  }

  window.fetch = async (input, init = {}) => {
    const address = typeof input === "string" ? new URL(input, location.href) : null;
    if (!address || address.origin !== location.origin || !address.pathname.startsWith("/api/") || (init.body && typeof init.body !== "string")) return real(input, init);
    const path = address.pathname;
    const method = (init.method ?? "GET").toUpperCase();
    const key = `${method} ${path}${address.search}${init.body ? ` ${init.body}` : ""}`;
    const isAction = method !== "GET" && acts.some((a) => a.test(path));
    const isLooks = method !== "GET" && LOOKS.test(path);
    if (!isAction && !isLooks) {
      const found = await find(key);
      init.signal?.throwIfAborted();
      if (found) return new Response(found, { headers: { "Content-Type": "application/json" } });
    }
    const got = await ask(input, init);
    if (!got.ok) return got;
    if (isAction) {
      isLive = true;
      note("live");
      kept.clear();
    } else if (isLooks) {
      hasLooks = true;
      note("looks");
    } else if (!isLive && !MINE.test(key)) {
      const copy = got.clone();
      void copy.text().then((text) => { if (!isLive && text.length < LARGEST && kept.size < MOST) kept.set(key, text); }, () => {});
    }
    if (path === "/api/jobs/start" || (started.size && path.startsWith("/api/jobs/"))) void watch(path, init.body ? JSON.parse(init.body) : null, got.clone());
    return got;
  };

  // The bar changes the page without loading it anew. The app's router listens to this.
  window.kopialensDemo = { go: (path) => history.pushState({}, "", path) };

  // Once the first screen stands: the other pages' answers, and a visit, so that the first question of the visitor's own doesn't wait
  const calm = window.requestIdleCallback ?? ((run) => setTimeout(run, 400));
  window.addEventListener("load", () => calm(() => { void later(); void enter(); }, { timeout: 2500 }));
})();
