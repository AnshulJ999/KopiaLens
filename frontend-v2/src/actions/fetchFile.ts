import { api } from "@/api/client";
import { appUrl } from "@/boot";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { hostQuery } from "@/data/host";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { i18next } from "@/text/i18n";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { type Item, sourceOf } from "./holders";

const ASK_ABOVE = 5 * 1024 ** 3;
const SLOW = 600;

const isDemo = (repo: string) => !!queryClient.getQueryData(appQuery.queryKey)?.repos.find((r) => r.id === repo)?.demo;
const t = i18next.getFixedT(null, "files");

let preparing = false;

/** One version of a file, for the version lists. */
export interface Version {
  content?: string | null | undefined;
}

/** Hands a file, or a folder as a .zip, to the browser. */
export async function downloadItem(item: Item, version?: Version): Promise<void> {
  const { repo, path, snapshot } = item;
  if (isDemo(repo)) return notifyWarning(t("download.demo"));
  if (preparing) return; // one at a time: a slow repository must not queue repeats
  const source = await sourceOf(item);
  if (!source) return;
  const wanted = {
    source, full_path: path, ...(snapshot && { snapshot_id: snapshot }), ...(version?.content && { content_id: version.content }), ...(version && { version: true }),
  };
  preparing = true;
  const slow = setTimeout(() => notify(t("download.preparing", { name: nameOf(path) })), SLOW);
  let info;
  try {
    const plan = await api.post("/api/restore/plan", { repo, items: [wanted], target_mode: "folder", target: "_", preview: false });
    [info] = plan.items;
  } catch (error) {
    return notifyFailure(error);
  } finally {
    clearTimeout(slow);
    preparing = false;
  }
  if (!info) return;
  if ((info.size ?? 0) > ASK_ABOVE) {
    const yes = await ask({
      title: t("download.title", { name: info.name }),
      facts: [
        [t("download.size"), format.size(info.size ?? 0)], [t("download.files"), format.count(info.files ?? 0)],
        ...(info.snap_time ? [[t("download.snapshot"), format.moment(info.snap_time)] as const] : []),
        ...(info.expired ? [[t("download.modified"), t("download.expired")] as const] : []),
      ],
      ...(info.type === "d" && { callout: t("download.zipFirst") }),
      confirm: t("download.confirm"),
    });
    if (!yes) return;
  } else if (info.expired) notifyWarning(t("download.expiredNote"));
  const query = new URLSearchParams({ repo, ...Object.fromEntries(Object.entries(wanted).map(([name, value]) => [name, String(value)])) });
  const link = document.createElement("a");
  link.href = appUrl(`/api/restore/download?${query}`);
  // In a tab of its own, so that an error answer can't take the app's place.
  link.target = "_blank";
  link.rel = "noopener";
  link.click();
  if (info.type === "d") notify(t("download.building", { name: info.name }));
}

/** What the mount action is called on this computer. */
export const mountLabel = (): string => {
  const host = queryClient.getQueryData(hostQuery.queryKey);
  return host?.can_open ? t("mount.open", { app: host.file_manager ?? "" }) : t("mount.only");
};

/** Mounts a snapshot as a drive or folder and opens it at this path. */
export async function mountItem(item: Item): Promise<void> {
  if (isDemo(item.repo)) return notifyWarning(t("mount.demo"));
  const source = await sourceOf(item);
  if (!source) return;
  notify(t("mount.mounting"));
  try {
    const { shown, mountpoint } = await api.post("/api/actions/mount-open", { repo: item.repo, snapshot_id: item.snapshot ?? null, source, full_path: item.path || null });
    const host = queryClient.getQueryData(hostQuery.queryKey);
    const at = t("mount.done", { place: shown || mountpoint });
    notify(host?.can_open ? `${at} ${t("mount.opening", { app: host.file_manager ?? "" })}` : at);
    void queryClient.invalidateQueries({ queryKey: appKey("mounts") });
  } catch (error) {
    notifyFailure(error);
  }
}
