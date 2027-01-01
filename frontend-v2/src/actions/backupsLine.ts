import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { engineQuery, type RepoEngine } from "@/data/engine";
import { writeModeQuery } from "@/data/permissions";
import * as format from "@/format/format";

const APPS = ["kopiaui", "blinkdisk", "kopia", "kopialens", "none"] as const;
const TWO_DAYS = 2 * 86_400_000;

/** Who makes a repository's backups and how that is going, in one line; null where nothing is known. */
export function useBackupsLine(repo: string): { text: string; tip: string; tone: "warn" | "danger" | undefined } | null {
  const { t } = useTranslation(["backups", "actions"]);
  const { data: modes } = useQuery(writeModeQuery);
  const { data: engine, dataUpdatedAt } = useQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  if (!engine) return null;
  const app = (id: string) => { const known = APPS.find((a) => a === id); return known ? t(`app.${known}`) : id; };
  const seen = engine.evidence ?? {};
  const words = ({ choice, state, until_restart, next }: RepoEngine): string => {
    if (choice === "kopialens") {
      if (until_restart) return t("line.takesOver");
      switch (state) {
        case "running": return next ? t("line.hereNext", { when: format.time(next, true).shown }) : t("line.here");
        case "starting": return t("line.starting");
        case "paused": return t("line.paused");
        case "maintenance": return t("line.maintenance");
        case "blocked": return t("line.blocked", { app: app(engine.engine) });
        case "failed": return t("line.failed");
        case "write_mode": return t("line.writeMode", { mode: t(`actions:level.${modes?.repos[repo]?.mode ?? "full"}`) });
        default: return t("line.here");
      }
    }
    if (engine.engine !== "none") return t("line.app", { app: app(engine.engine) });
    if (!seen.known) return t("line.checking");
    if (!seen.last_snapshot) return t("line.none");
    if (!seen.overdue && dataUpdatedAt - format.toDate(seen.last_snapshot).getTime() < TWO_DAYS) return t("line.elsewhere");
    return t("line.last", { when: format.ago(seen.last_snapshot) });
  };
  const late = engine.choice !== "kopialens" && engine.engine === "none" && !!seen.overdue;
  const when = seen.last_snapshot && format.ago(seen.last_snapshot);
  const tip = engine.choice === "kopialens" || !when ? t("line.tip")
    : [seen.by ? t("line.lastTipFrom", { when, owner: seen.by }) : t("line.lastTip", { when }), ...(late ? [t("line.lateTip")] : [])].join(". ");
  const broken = engine.choice === "kopialens" && ["blocked", "failed"].includes(engine.state) && !engine.until_restart;
  const tone = broken ? "danger" as const : engine.until_restart || engine.state === "paused" || engine.state === "write_mode" || late ? "warn" as const : undefined;
  return { text: words(engine), tip, tone };
}
