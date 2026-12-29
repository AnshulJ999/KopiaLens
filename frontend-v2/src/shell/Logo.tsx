import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { helpQuery, versionName } from "@/data/help";
import { licenceQuery } from "@/data/permissions";
import { usePref } from "@/state/prefs";

const DARK = "#0f766e";
const K = ({ stem, mid, leg }: { stem: string; mid: string; leg: string }) => (
  <g transform="translate(-3 0)">
    <rect x="10" y="8" width="11" height="48" rx="2" fill={stem} />
    <polygon points="24,30 45,8 57,8 36,30" fill={mid} />
    <polygon points="28,35 40,35 60,56 48,56" fill={leg} />
  </g>
);

/** The mark chosen in Settings > Appearance. Shapes match packaging/build_logos.py. */
export function Mark({ id, className = "size-7" }: { id: string; className?: string }) {
  const themed = <K stem="var(--logo-stem)" mid="var(--logo-mid)" leg="var(--logo-leg)" />;
  return (
    <svg viewBox="0 0 64 64" aria-hidden="true" className={`${className} shrink-0`}>
      {id === "k6s" ? themed
        : id === "k3a" ? <><circle cx="32" cy="32" r="26" fill="none" strokeWidth="5" stroke="var(--logo-ring)" /><g transform="translate(32 32) scale(0.46) translate(-32 -32)">{themed}</g></>
          : id === "tile" ? <><rect x="1" y="1" width="62" height="62" rx="14" fill={DARK} /><g transform="translate(32 32) scale(0.7) translate(-32 -32)"><K stem="#fff" mid="rgb(255 255 255 / 62%)" leg="#fbbf24" /></g></>
            : <><circle cx="32" cy="32" r="27" fill={DARK} /><g transform="translate(32 32) scale(0.52) translate(-32 -32)"><K stem="#fff" mid="#fff" leg="#f59e0b" /></g></>}
    </svg>
  );
}

const MARK = "-ml-1 self-start text-[0.59375rem] leading-3.5 font-semibold tracking-[0.08em] uppercase";

/** Pro while a licence is active, Beta on a test version. */
function Marks() {
  const { t } = useTranslation("shell");
  const hidden = usePref("show_pro_badge") === false;
  const hidesBeta = usePref("show_beta_badge") === false;
  const { data: licence } = useQuery(licenceQuery);
  const { data: update } = useQuery({ ...helpQuery, select: (h) => h.update });
  return (
    <>
      {licence?.state === "active" && !hidden && (
        <span title={[licence.plan, ...(licence.name ? [t("header.licensedTo", { name: licence.name })] : [])].join(", ")} className={`${MARK} text-ok`}>Pro</span>
      )}
      {update?.beta && !hidesBeta && <span data-testid="beta-mark" title={t("header.beta", { version: versionName(update) })} className={`${MARK} text-warn`}>Beta</span>}
    </>
  );
}

export function Logo() {
  const { t } = useTranslation("shell");
  const navigate = useNavigate();
  const { data: logo } = useQuery({ ...appQuery, select: (s) => String(s.settings.kopialens?.logo ?? "k3g") });
  return (
    <button type="button" title={t("header.home")} className="flex shrink-0 items-center gap-[0.4rem] text-lg font-semibold" translate="no"
      onClick={() => void navigate({ to: "/$repo", params: (now) => ({ repo: now.repo ?? "" }) })}>
      {logo !== "none" && <Mark id={logo ?? "k3g"} />}
      <span className={logo === "none" ? "" : "@max-[48rem]:hidden"}>Kopia<span className="text-ok">Lens</span></span>
      <Marks />
    </button>
  );
}
