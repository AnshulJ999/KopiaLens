import { Fragment } from "react";
import { useTranslation } from "react-i18next";
import { useIsPhone } from "@/look/layout";
import { savePrefs } from "@/state/prefs";
import { Help } from "@/ui/Help";
import { notifyFailure } from "@/ui/notice";
import { LateInput } from "@/ui/parts";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { FOLDER_MODES, type FolderChoice, type SearchView } from "./data";

interface Props {
  view: SearchView;
  change: (change: Partial<SearchView>) => void;
  folders: FolderChoice;
}

/** Which folders the Folders and Both lists show. */
export function FolderChoices({ view, change, folders }: Props) {
  const { t } = useTranslation("search");
  const phone = useIsPhone();
  const save = (prefs: Record<string, unknown>) => savePrefs(prefs).catch(notifyFailure);
  const field = (id: string, name: string, value: string, set: (text: string) => void, more: { tip?: string; hint?: string; min?: number; step?: number; leaves?: number } = {}) => ({
    id, tip: more.tip, ...(more.leaves && { leaves: more.leaves }),
    node: (
      <label title={more.tip} className="flex shrink-0 items-center gap-1.5 text-xs phone:justify-between">{name}
        <LateInput type="number" min={more.min ?? 0} step={more.step ?? 1} value={value} placeholder={more.hint} onCommit={set} data-testid={`folders-${id}`} className="h-7 w-16 bg-surface text-xs phone:h-10" />
      </label>
    ),
  });
  const fields = [
    field("min-depth", t("folders.minDepth"), folders.minDepth > 1 ? String(folders.minDepth) : "", (v) => void save({ group_min_depth: Number(v) || 0 }), { tip: t("folders.minDepthTip"), hint: "1", min: 1 }),
    field("max-depth", t("folders.maxDepth"), String(folders.depth), (v) => void save({ group_depth: Number(v) || 3 }), { min: 1 }),
    field("min-gb", t("folders.minGb"), view.folderGb, (folderGb) => change({ folderGb }), { hint: "0", step: 0.1 }),
    field("min-files", t("folders.minFiles"), view.folderFiles, (folderFiles) => change({ folderFiles }), { hint: "0" }),
  ];
  const others: ToolItem[] = [
    {
      id: "mode", choice: t("folders.mode"), tip: t(`folders.${folders.mode}Tip`), testId: "folders-mode", leaves: 2, value: folders.mode,
      choices: FOLDER_MODES.map((id) => ({ id, label: t(`folders.${id}`), tip: t(`folders.${id}Tip`) })), onChoose: (mode) => void save({ group_depth_mode: mode }),
    },
    ...(folders.mode === "deepest" ? [{ id: "loose", check: t("folders.loose"), tip: t("folders.looseTip"), testId: "folders-loose", leaves: 1, on: folders.loose, set: (on: boolean) => void save({ group_loose: on }) }] : []),
    { id: "help", node: <Help docs="search#files-folders-or-both">{t("folders.help")}</Help> },
  ];
  if (phone) {
    return (
      <details className="shrink-0 rounded-md border border-bd bg-surface px-3 text-xs">
        <summary className="cursor-pointer py-3 font-medium select-none">{t("folders.options")}</summary>
        <div className="grid grid-cols-2 gap-x-4 gap-y-2 pb-2">{fields.map(({ id, node }) => <Fragment key={id}>{node}</Fragment>)}</div>
        <div className="pb-2.5"><Toolbar items={others} label={t("folders.title")} /></div>
      </details>
    );
  }
  return <Toolbar items={[{ id: "title", node: <span className="shrink-0 text-xs font-medium">{t("folders.title")}</span> }, ...fields, ...others]} label={t("folders.title")} />;
}
