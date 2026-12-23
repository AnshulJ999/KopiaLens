import { Menu } from "@base-ui/react/menu";
import { CaretDown, Check, Eye, Lock } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { type Repo, repoKind } from "@/data/app";
import { writeModeQuery } from "@/data/permissions";
import { saveLastRepo } from "@/state/prefs";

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

/** The open repository, and the way to another one. */
export function RepoPicker({ repos, open }: { repos: readonly Repo[]; open: Repo }) {
  const { t } = useTranslation(["shell", "actions"]);
  const navigate = useNavigate();
  const kindName = useKindName();
  const { data: modes } = useQuery(writeModeQuery);
  // A mark only where KopiaLens may do less than everything.
  const mark = (repo: Repo) => {
    const mode = repo.kind === "backblaze" ? undefined : modes?.repos[repo.id]?.mode;
    if (!mode || mode === "full") return null;
    const title = t("header.permissions", { mode: t(`actions:level.${mode}`) });
    const Icon = mode === "read_only" ? Eye : Lock;
    return <span title={title} className="text-warn"><Icon size={14} aria-label={title} /></span>;
  };
  const choose = (id: string) => {
    void saveLastRepo(id);
    void navigate({ to: "/$repo", params: { repo: id } });
  };
  return (
    <Menu.Root>
      <Menu.Trigger title={t("header.switchRepo")} data-testid="repo-picker"
        className="tap flex h-[2.125rem] max-w-64 min-w-0 items-center gap-2 rounded-md border border-bd bg-surface px-2 text-(length:--fs-md) hover:bg-hover">
        <span className="truncate" translate="no">{open.name}</span>{mark(open)}<CaretDown size={12} className="shrink-0 text-muted" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="start" sideOffset={4} className="z-50">
          <Menu.Popup className="kl-pop max-h-(--available-height) w-64 overflow-auto rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
            <Menu.RadioGroup value={open.id} onValueChange={choose}>
              {repos.map((repo) => (
                <Menu.RadioItem key={repo.id} value={repo.id} closeOnClick className="flex cursor-default items-center gap-2 px-3 py-1.5 outline-none data-highlighted:bg-hover touch:py-2.5">
                  <span className="grid w-4 place-items-center text-ok"><Menu.RadioItemIndicator><Check size={14} /></Menu.RadioItemIndicator></span>
                  <span className="flex-1 truncate" translate="no">{repo.name}</span>{mark(repo)}
                  <span className="text-(length:--fs-xs) text-muted">{kindName(repo)}</span>
                </Menu.RadioItem>
              ))}
            </Menu.RadioGroup>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
