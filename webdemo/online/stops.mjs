// What the bar above the app offers, for Alex's PC. The first one is what the demo opens with.
// `start`: the line under it in the welcome. `touch`: the hint for a screen without a mouse. `tries`: more to click in the hint.
export const STOPS = [
  { name: "Overview", to: "1/dashboard", hint: "Everything Alex backs up, where it goes, and whether it's on time." },
  {
    name: "Find a lost file", to: "1/search?q=annual%20report&deleted=true", start: "Alex deleted a report almost a year ago",
    hint: "Alex deleted this report almost a year ago. The backups still have it: right-click it, choose Restore, and put it back where it came from.",
    touch: "Alex deleted this report almost a year ago. The backups still have it: tap its dots, choose Restore, and put it back where it came from.",
    tries: [{ name: "Photos from Iceland", to: "1/search?q=iceland" }, { name: "Videos over 1 GB", to: "1/search?q=size%3A%3E1gb%20ext%3Amp4" }, { name: "Invoices", to: "1/search?q=invoice%20ext%3Apdf" }],
  },
  { name: "What takes the space?", to: "1/tree?source=*ALL*", start: "See what each folder costs in the backups", hint: "Open any folder to see what it takes up in the backups, and what deleting it would free." },
  { name: "What isn't backed up?", to: "1/excluded?folder=I%3A%5C", hint: "Two large folders on this drive are in no backup. Click a status to see why." },
  { name: "If a drive failed", to: "1/tools?tool=recovery&drive=demo-i", start: "What would come back, and what would be gone", hint: "What would come back, where from, and what would be gone for good." },
  { name: "Keep less, save space", to: "1/snapshots?view=simulate", hint: "Type other numbers and see what each folder would free, before anything changes." },
];
