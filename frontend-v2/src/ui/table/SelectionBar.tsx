import { CaretDown } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { type Action, type Permissions, stateOf } from "@/actions/action";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { entriesOf } from "@/ui/menu/ActionMenu";
import { DropMenu } from "@/ui/menu/DropMenu";
import { testId } from "@/ui/testids";

interface Props<Row> {
  rows: readonly Row[];
  /** The table's own actions: the ones with a short name stand here, the red ones together behind "Delete". */
  actions: readonly (Action<Row> | null)[];
  may: Permissions;
  onClear: () => void;
}

/** What can be done to the picked rows. It floats over the end of the table, so picking a row moves nothing. */
export function SelectionBar<Row>({ rows, actions, may, onClear }: Props<Row>) {
  const { t } = useTranslation("common");
  if (!rows.length) return null;
  const offered = actions.filter((a): a is Action<Row> => !!a && (!!a.short || !!a.danger));
  const deletes = entriesOf(offered.filter((a) => a.danger), rows, may);
  return (
    <div role="toolbar" aria-label={t("selected", { count: rows.length })} data-testid="selection-bar"
      className="kl-arrive absolute bottom-5 left-1/2 z-10 flex max-w-full -translate-x-1/2 items-center gap-1 rounded-md border border-[color-mix(in_srgb,var(--link)_35%,var(--bd))] bg-[color-mix(in_srgb,var(--link)_10%,var(--surface))] py-1 pr-1.5 pl-3 shadow-xl">
      <b className="mr-1 text-(length:--fs-sm) font-semibold whitespace-nowrap">{t("selected", { count: rows.length })}</b>
      {offered.filter((a) => !a.danger).map((a) => {
        const state = stateOf(a, rows, may);
        return state.shown && a.short && (
          <Button key={a.id} look="quiet" disabled={state.reason !== null} title={state.reason ?? undefined} data-testid={`bar-${testId.action(a.id)}`} onClick={() => void a.run(rows)}>{say(a.short)}</Button>
        );
      })}
      {deletes.length > 0 && <DropMenu entries={deletes} align="end" button={<Button look="danger-line" data-testid="bar-delete">{t("delete")}<CaretDown size={12} /></Button>} />}
      <Button look="quiet" title={t("clearTip")} onClick={onClear}>{t("clear")}</Button>
    </div>
  );
}
