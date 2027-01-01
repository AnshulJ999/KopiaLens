import { Link, useParams, useRouterState } from "@tanstack/react-router";
import { addressFollows } from "@/address/history";
import { useQuery } from "@tanstack/react-query";
import { appQuery } from "@/data/app";
import { DENSITIES, FONTS, setDensity, setFont, setTheme, THEMES, useAppearance } from "@/look/appearance";
import { useIsPhone, useIsTouch } from "@/look/layout";
import { cn } from "@/ui/cn";

// Stands where the screens will be until the first one is built. Plain English on purpose: it is
// removed before anyone but the builders sees it.
const COLOURS = [
  "bg-canvas", "bg-surface", "bg-surface2", "bg-head", "bg-hover", "bg-sel", "bg-ok-bg", "bg-warn-bg", "bg-danger-bg",
  "bg-accent-bg", "bg-ok-solid", "bg-danger-solid", "bg-accent-solid", "bg-primary", "bg-tab-on", "bg-term",
];

export const SetupNeeded = () => (
  <p className="grid h-full place-items-center text-sm">Setup isn't finished. Finish it in the classic page.</p>
);

export function Foundation({ open }: { open: string }) {
  const repos = useQuery(appQuery).data?.repos ?? [];
  const look = useAppearance();
  const phone = useIsPhone();
  const touch = useIsTouch();
  const { tab } = useParams({ strict: false });
  const address = useRouterState({ select: (s) => s.location.href });
  const chip = (on: boolean) => cn("h-(--ctl-h) rounded-md border border-bd px-2.5 text-xs", on ? "bg-sel" : "bg-surface hover:bg-hover");
  const facts = {
    "Address": address,
    "Browser address follows": addressFollows ? "yes" : "no",
    "Open": `${open} / ${tab}`,
    "Layout": `${phone ? "phone" : "desktop"}${touch ? ", touch" : ""}`,
  };
  return (
    <div className="mx-auto flex h-full max-w-4xl flex-col gap-5 overflow-auto text-sm">
      <section className="flex flex-wrap gap-1.5" aria-label="Repositories">
        {repos.map((r) => (
          <Link key={r.id} to="/$repo" params={{ repo: r.id }} className={cn(chip(r.id === open), "inline-flex items-center")}>{r.name}</Link>
        ))}
      </section>
      <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-1 rounded-lg border border-bd bg-surface p-4" data-testid="foundation-facts">
        {Object.entries(facts).map(([name, value]) => (
          <div key={name} className="contents"><dt className="text-muted">{name}</dt><dd className="break-all">{value}</dd></div>
        ))}
      </dl>
      <section className="grid grid-cols-4 gap-1.5 phone:grid-cols-2" aria-label="Themes">
        {THEMES.map((t) => (
          <button key={t.id} type="button" onClick={() => void setTheme(t.id)} className={cn(chip(look.theme === t.id), "flex items-center gap-2")}>
            <span className="size-4 rounded-full border border-bd" style={{ background: t.swatch }} />{t.id}
          </button>
        ))}
        <button type="button" onClick={() => void setTheme("system")} className={chip(look.theme === "system")}>system</button>
      </section>
      <section className="flex flex-wrap gap-1.5" aria-label="Density and font">
        {DENSITIES.map((d) => <button key={d} type="button" onClick={() => void setDensity(d)} className={chip(look.density === d)}>{d}</button>)}
        {FONTS.map((f) => <button key={f} type="button" onClick={() => void setFont(f)} className={chip(look.font === f)}>{f}</button>)}
      </section>
      <section className="grid grid-cols-4 gap-1.5 phone:grid-cols-2" aria-label="Colours">
        {COLOURS.map((c) => (
          <div key={c} className="rounded-md border border-bd bg-surface p-2 text-xs text-muted"><div className={cn("mb-1 h-8 rounded-sm border border-bd-soft", c)} />{c.slice(3)}</div>
        ))}
      </section>
      <p>
        <span className="text-fg">Text</span> <span className="text-muted">muted</span> <span className="text-faint">faint</span>{" "}
        <span className="text-ok">ok</span> <span className="text-warn">warning</span> <span className="text-danger">danger</span>{" "}
        <span className="text-link">link</span> <span className="text-accent">accent</span> <code className="font-mono">C:\Users\Sam</code>
      </p>
    </div>
  );
}
