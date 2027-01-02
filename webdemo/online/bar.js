// The bar above the app: what to see first, a hint for each of it, and a line once an action has worked.
const STOPS = {{STOPS}};
const DONE = {
  restore: "That's how a restore works. Now try it on your own backups.",
  snapshot_delete: "That's how you make room. Now see what your own backups hold.",
};
const frame = document.querySelector("iframe");
const nav = document.querySelector("nav");
const tip = document.querySelector("#tip");
const done = document.querySelector("#done");
const welcome = document.querySelector("dialog");
const more = document.querySelector("#more");
const veil = document.querySelector("#veil");
const isPhone = matchMedia("(max-width: 640px)");
const isTouch = matchMedia("(hover: none)").matches;
const make = (tag, more, ...children) => { const e = Object.assign(document.createElement(tag), more); e.append(...children); return e; };
const seen = { has: () => { try { return !!sessionStorage.getItem("kl-demo-welcome"); } catch { return false; } }, note: () => { try { sessionStorage.setItem("kl-demo-welcome", "1"); } catch { /* it is shown again then */ } } };

/** Changes the page inside the app. Until the app is there, the frame simply opens at that address. */
function open(to) {
  const inside = frame.contentWindow?.kopialensDemo;
  if (inside) inside.go(`/next/${to}`); else frame.src = `/next/${to}`;
}

function go(stop) {
  for (const b of nav.children) if (b.textContent === stop.name) b.setAttribute("aria-current", "true"); else b.removeAttribute("aria-current");
  nav.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "center", behavior: "smooth" });
  const tries = (stop.tries ?? []).map((t) => make("button", { type: "button", className: "try", textContent: t.name, onclick: () => open(t.to) }));
  tip.querySelector("p").replaceChildren((isTouch && stop.touch) || stop.hint, ...(tries.length ? [" ", make("span", {}, "Or try: ", ...tries)] : []));
  tip.hidden = false;
  open(stop.to);
}

/** The stops on a phone, where they are a menu. */
function unfold(isOpen) {
  more.setAttribute("aria-expanded", String(isOpen));
  veil.hidden = !isOpen;
}
more.addEventListener("click", () => unfold(more.getAttribute("aria-expanded") === "false"));
veil.addEventListener("click", () => unfold(false));
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !veil.hidden) { unfold(false); more.focus(); } });
isPhone.addEventListener("change", () => unfold(false));

// The hint floats over the app on a phone, so it leaves with the first tap there, before a menu or a dialog opens under it
const leaveWithTap = () => frame.contentDocument?.addEventListener("click", () => { if (isPhone.matches) tip.hidden = true; }, true);
frame.addEventListener("load", leaveWithTap);
if (frame.contentDocument?.readyState === "complete") leaveWithTap();

for (const stop of STOPS) nav.append(make("button", { type: "button", textContent: stop.name, onclick: () => { unfold(false); go(stop); } }));
nav.firstElementChild.setAttribute("aria-current", "true");
for (const bar of [tip, done]) bar.querySelector("button").addEventListener("click", () => { bar.hidden = true; });

for (const stop of STOPS.filter((s) => s.start)) {
  welcome.querySelector("ul").append(make("li", {}, make("button", { type: "button", onclick: () => { welcome.close(); go(stop); } }, make("b", { textContent: stop.name }), make("span", { textContent: stop.start }))));
}
welcome.querySelector("#around").addEventListener("click", () => welcome.close());
welcome.addEventListener("close", seen.note);
welcome.addEventListener("click", (e) => { if (e.target === welcome) welcome.close(); });
if (!seen.has()) welcome.showModal();

const said = new Set();
window.addEventListener("message", ({ origin, data }) => {
  const text = origin === location.origin && data?.demo === "done" && DONE[data.kind];
  // Once for each kind of action, and not while another one is being read
  if (!text || said.has(data.kind)) return;
  said.add(data.kind);
  done.querySelector("p").textContent = text;
  tip.hidden = true;
  done.hidden = false;
});
