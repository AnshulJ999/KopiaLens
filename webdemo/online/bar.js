// The bar above the app: a few things worth seeing first, each with a line on what to look at.
const STOPS = [
  { name: "Overview", to: "1/dashboard", hint: "Everything that is backed up, where it goes, and whether it is on time." },
  { name: "Find a lost file", to: "1/search?q=camera%20import&deleted=true", hint: "These videos were deleted from the disk weeks ago, and your backups still have them. Right-click one to restore it.", touch: "These videos were deleted from the disk weeks ago, and your backups still have them. Tap the dots on one to restore it." },
  { name: "What takes the space?", to: "1/tree?source=*ALL*", hint: "Open any folder to see what it takes up in your backups, and what deleting it would free." },
  { name: "What isn't backed up?", to: "1/excluded?folder=D%3A%5C", hint: "Every folder that no backup has. Click a status to see why, or to back it up." },
  { name: "If a drive failed", to: "1/tools?tool=recovery&drive=demo-c", hint: "What would come back, where from, and what would be gone for good." },
  { name: "Keep less, save space", to: "1/snapshots?view=simulate", hint: "Type other numbers and see what each folder would free, before anything changes." },
];
const frame = document.querySelector("iframe");
const nav = document.querySelector("nav");
const tip = document.querySelector("aside");

function go(stop, button) {
  for (const b of nav.children) b.removeAttribute("aria-current");
  button.setAttribute("aria-current", "true");
  tip.querySelector("p").textContent = (matchMedia("(hover: none)").matches && stop.touch) || stop.hint;
  tip.hidden = false;
  frame.src = `/next/${stop.to}`;
}
for (const stop of STOPS) {
  const button = Object.assign(document.createElement("button"), { type: "button", textContent: stop.name });
  button.addEventListener("click", () => go(stop, button));
  nav.append(button);
}
tip.querySelector("button").addEventListener("click", () => { tip.hidden = true; });
frame.src = `/next/${STOPS[0].to}`;
nav.firstElementChild?.setAttribute("aria-current", "true");
