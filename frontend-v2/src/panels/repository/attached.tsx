import type { ReactNode } from "react";
import { Trans, useTranslation } from "react-i18next";
import { showDocs } from "@/panels/help/openDocs";
import { Note } from "@/ui/parts";

const Guide = ({ children }: { children?: ReactNode }) => <button type="button" className="text-link underline" onClick={() => showDocs("docker", "folders")}>{children}</button>;
/** A container sees only the folders that were attached to it. */
export function NoFolderAttached() {
  const { t } = useTranslation("connect");
  return <Note data-testid="connect-no-folder"><Trans t={t} i18nKey="docker" components={{ code: <code translate="no" />, guide: <Guide /> }} /></Note>;
}
