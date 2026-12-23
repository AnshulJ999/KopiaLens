import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { showExclude } from "@/panels/exclude/Exclude";
import { isSmart, type Rule, type Thing, variantsQuery } from "@/panels/exclude/data";
import { usePolicyName } from "@/panels/exclude/names";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { List, ListRow, Pill, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import { ProMark } from "@/ui/pro";

/** Rules that match everything under their policy's folder. */
const EVERYTHING = new Set(["/**", "/*", "**", "*", "/"]);
const SMALL = "h-5.5";
const RULES_SHOWN = 8;

/** Ready-made rules that stop backing a file or folder up, each with the policy it would go to. */
export function RuleIdeas({ repo, thing, rules = [] }: { repo: string; thing: Thing; rules?: readonly string[] | undefined }) {
  const { t } = useTranslation(["thing", "exclude", "files", "common"]);
  const policyName = usePolicyName(repo);
  const { data, error } = useQuery(variantsQuery(repo, thing));
  const exclude = (mode: "exclude" | "delete", rule?: Rule) => showExclude(repo, [thing], mode, rule);
  return (
    <Section title={t("stop.title")} count={data && t("exclude:rules", { count: data.length })}
      actions={<><Button className="h-6" onClick={() => exclude("delete")}>{t("files:excludeDelete")} <ProMark feature="exclude_delete" repo={repo} /></Button><Button look="quiet" className="h-6" onClick={() => exclude("exclude")}>{t("files:exclude")}</Button></>}>
      <List whole>
        {error ? <ListRow className="text-danger">{error.message}</ListRow> : !data && <ListRow className="text-muted">{t("exclude:reading")}</ListRow>}
        {data?.map((v) => {
          const rule: Rule = { shape: v.spec.shape as Rule["shape"], level: v.spec.level, where: v.spec.where as Rule["where"], leaf: v.spec.leaf ?? "" };
          const all = v.patterns.some((p) => EVERYTHING.has(p.trim()));
          return (
            <ListRow key={v.label} className="flex-wrap">
              <span className="w-42 shrink-0 text-muted">{v.label} {isSmart(rule.shape) && <ProMark feature="exclude_smart" repo={repo} />}</span><span translate="no" className="min-w-40 flex-1 font-mono break-all">{v.patterns.join("   ")}</span>
              <span className="shrink-0 text-muted" title={t("stop.goesTip", { policy: policyName(v.target) })}>{t("stop.goes", { policy: policyName(v.target) })}</span>
              {v.already_excluded && <Pill>{t("exclude:alreadyOut")}</Pill>}{all && <Pill tone="danger" tip={t("stop.wholeTip", { policy: policyName(v.target) })}>{t("stop.whole")}</Pill>}
              <Button look="quiet" className={SMALL} onClick={() => exclude("exclude", rule)}>{t("files:exclude")}</Button><Button look="quiet" className={SMALL} onClick={() => copyText(v.patterns.join("\n"))}>{t("common:copy")}</Button>
            </ListRow>
          );
        })}
      </List>
      {rules.length > 0 && <Note>{t("stop.here")} <span translate="no" className="font-mono">{rules.slice(0, RULES_SHOWN).join("  ·  ")}{rules.length > RULES_SHOWN && " …"}</span></Note>}
    </Section>
  );
}
