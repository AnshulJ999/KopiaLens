import { useTranslation } from "react-i18next";
import type { NotRestored as Missing } from "@/data/jobs";
import * as format from "@/format/format";
import { List, ListRow, Pill, Section } from "@/ui/panel/parts";

const LONGEST = 80;
const shortened = (said: string): string => (said.length > LONGEST ? `${said.slice(0, LONGEST).trimEnd()}…` : said);

/** What a restore had to leave out, and why. kopia's own words for it are in each line's tooltip. */
export function NotRestored({ of: { count, items = [] } }: { of: Missing }) {
  const { t } = useTranslation("jobs");
  if (!items.length) return null;
  return (
    <div className="border-b border-bd px-4 py-3">
      <Section title={t("notRestored.title")} count={items.length < count ? t("notRestored.first", { shown: format.count(items.length) }) : undefined} data-testid="not-restored">
        <List className="max-h-[30vh] phone:max-h-[40vh]">
          {items.map((item) => (
            <ListRow key={item.path} title={item.said} className="flex-wrap">
              <span translate="no" className="min-w-40 flex-1 font-mono break-all">{item.path}</span>
              {item.is_dir && <Pill>{t("notRestored.folder")}</Pill>}
              <span className="shrink-0 text-muted">{item.why === "other" ? shortened(item.said) : t(`notRestored.why.${item.why}`)}</span>
            </ListRow>
          ))}
        </List>
      </Section>
    </div>
  );
}
