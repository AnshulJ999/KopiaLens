import { useTranslation } from "react-i18next";
import { Button } from "@/ui/Button";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Note, Segments } from "@/ui/parts";
import { resetLayout, useAppAlign, useLayout } from "./layouts";

const ALIGNS = ["auto", "start", "center", "end"] as const;

function Done() {
  const { t } = useTranslation("common");
  return <Button look="primary" onClick={useClosePanel()}>{t("done")}</Button>;
}

/** One table's own alignment and how it uses the width. */
export function TableLayout({ table, name, onClose }: { table: string; name: string; onClose: () => void }) {
  const { t } = useTranslation("table");
  const [layout, change] = useLayout(table);
  const appAlign = useAppAlign();
  return (
    <Panel id="table-layout" size="small" title={t("layout.title", { table: name })} onClose={onClose}
      footer={{ start: <Button title={t("layout.resetTip")} onClick={() => resetLayout(table)}>{t("layout.reset")}</Button>, end: <Done /> }}>
      <div className="space-y-4 p-4">
        <section>
          <h3 className="mb-1.5 font-medium">{t("layout.align")}</h3>
          <Segments
            label={t("layout.align")}
            value={layout.aligned ?? "default"}
            choices={[{ id: "default", label: t("layout.appDefault", { align: t(`layout.aligns.${appAlign}`) }) }, ...ALIGNS.map((id) => ({ id, label: t(`layout.aligns.${id}`) }))]}
            onChoose={(id: "default" | (typeof ALIGNS)[number]) => change({ aligned: id === "default" ? undefined : id })}
          />
          <Note className="mt-1.5">{t("layout.alignNote")}</Note>
        </section>
        <section>
          <h3 className="mb-1.5 font-medium">{t("layout.width")}</h3>
          <Segments
            label={t("layout.width")}
            value={layout.fit ? "fit" : "fill"}
            choices={[{ id: "fill", label: t("layout.fill") }, { id: "fit", label: t("layout.fit") }]}
            onChoose={(id) => change({ fit: id === "fit" ? true : undefined })}
          />
          <Note className="mt-1.5">{t("layout.widthNote")}</Note>
        </section>
      </div>
    </Panel>
  );
}
