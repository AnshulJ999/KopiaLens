import { Menu } from "@base-ui/react/menu";
import { CaretDown, Check, Eye, Lock } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useApartTip } from "@/address/apartTip";
import { openedApart, openRepo } from "@/address/view";
import { type Repo, repoKind } from "@/data/app";
import { writeModeQuery } from "@/data/permissions";
import { useDesign } from "@/look/design";
import { showAddRepository, showMoveConnection } from "@/panels/repository/open";
import { openSettings } from "@/panels/settings/openSettings";
import { cn } from "@/ui/cn";
import { MenuEntries, type MenuEntry } from "@/ui/menu/entries";

const STORAGE = ["filesystem", "sftp", "s3", "b2", "gcs", "azureBlob", "webdav", "rclone", "gdrive", "server"] as const;

/** What a repository is or where it is kept, in a word or two. */
function useKindName(): (repo: Repo) => string {
  const { t } = useTranslation("shell");
  return (repo) => {
    if (repoKind(repo) === "backblaze") return t("storage.backblaze");
    const type = repo.storage?.type;
    const known = STORAGE.find((s) => s === type);
    return known ? t(`storage.${known}`) : type || t("storage.unknown");
  };
}

/** A mark only where KopiaLens may do less than everything. */
function Mark({ repo }: { repo: Repo }) {
  const { t } = useTranslation(["shell", "actions"]);
  const { data: modes } = useQuery(writeModeQuery);
  const mode = repo.kind === "backblaze" ? undefined : modes?.repos[repo.id]?.mode;
  if (!mode || mode === "full") return null;
  const title = t("header.permissions", { mode: t(`actions:level.${mode}`) });
  const Icon = mode === "read_only" ? Eye : Lock;
  return <span title={title} className="shrink-0 text-warn"><Icon size={14} aria-label={title} /></span>;
}

const BOX = "flex h-[2.125rem] min-w-0 items-center gap-2 rounded-md border border-bd bg-surface px-2 text-(length:--fs-md)";
const Face = ({ open }: { open: Repo }) => <><span className="truncate" translate="no">{open.name}</span><Mark repo={open} /><CaretDown size={14} className="shrink-0 text-muted" /></>;

/** As wide as the picker wants to be, for the row that shares out its room. */
export const RepoPickerSize = ({ open }: { open: Repo }) => <span className={cn(BOX, "max-w-64")}><Face open={open} /></span>;

/** The open repository, and the way to another one. */
export function RepoPicker({ repos, open }: { repos: readonly Repo[]; open: Repo }) {
  const { t } = useTranslation(["shell", "actions"]);
  const kindName = useKindName();
  const apartTip = useApartTip();
  const { data: modes } = useQuery(writeModeQuery);
  const short = useDesign<"today" | "short">("repomenu", "today") === "short";
  const mode = modes?.repos[open.id]?.mode;
  const kopia = repoKind(open) === "kopia";
  const entries: MenuEntry[] = [
    ...(!short && kopia && mode && mode !== "full" ? [{ id: "permissions", label: t("repoMenu.permissions", { level: t(`actions:level.${mode}`) }), run: () => openSettings("permissions") }] : []),
    { id: "add", label: t("repoMenu.add"), testId: "menu-add-repository", run: showAddRepository },
    ...(!short && kopia && !open.demo && !open.own_connection ? [{ id: "move", label: t("repoMenu.move"), run: () => showMoveConnection(open) }] : []),
    { id: "manage", label: t("repoMenu.manage"), testId: "menu-manage-repositories", run: () => openSettings("repositories") },
  ];
  return (
    <Menu.Root>
      <Menu.Trigger title={t("header.switchRepo")} data-testid="repo-picker"
        className={cn(BOX, "tap max-w-[min(16rem,100%)] hover:bg-hover")}>
        <Face open={open} />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="start" sideOffset={4} className="z-50">
          <Menu.Popup className="kl-pop max-h-(--available-height) w-max max-w-[min(26rem,var(--available-width))] min-w-64 overflow-auto rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
            <Menu.RadioGroup value={open.id} onValueChange={openRepo}>
              {repos.map((repo) => (
                <Menu.RadioItem key={repo.id} value={repo.id} closeOnClick title={apartTip} onClick={(e) => void openedApart(e, repo.id)} onAuxClick={(e) => void openedApart(e, repo.id)} className="flex cursor-default items-center gap-2 px-3 py-1.5 outline-none data-highlighted:bg-hover touch:py-2.5">
                  <span className="grid w-4 place-items-center text-ok"><Menu.RadioItemIndicator><Check size={14} /></Menu.RadioItemIndicator></span>
                  <span className="flex-1 truncate" translate="no">{repo.name}</span><Mark repo={repo} />
                  <span className="text-(length:--fs-xs) text-muted">{kindName(repo)}</span>
                </Menu.RadioItem>
              ))}
            </Menu.RadioGroup>
            <Menu.Separator className="my-1 h-px bg-bd-soft" />
            <div className="[&_[role=menuitem]]:pl-9"><MenuEntries entries={entries} /></div>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
