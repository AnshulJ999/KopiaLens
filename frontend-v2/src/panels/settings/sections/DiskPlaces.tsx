import { Folder } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { queryClient } from "@/data/client";
import { savePrefs, usePref } from "@/state/prefs";
import { Button } from "@/ui/Button";
import { notify, notifyFailure } from "@/ui/notice";
import { Field, Input, Note } from "@/ui/parts";
import { SetButton } from "../controls";
import { computersQuery, type DiskPlace, diskLookupQuery } from "../data";
import { Between, Row } from "../Row";

async function savePlaces(places: readonly DiskPlace[]): Promise<void> {
  await savePrefs({ disk_paths: places });
  void queryClient.invalidateQueries({ queryKey: ["excluded"] });
  void queryClient.invalidateQueries({ queryKey: diskLookupQuery.queryKey });
}

function PlaceForm({ place, places, onDone }: { place: DiskPlace | null; places: readonly DiskPlace[]; onDone: () => void }) {
  const { t } = useTranslation(["settings", "common"]);
  const { data: computers = [] } = useQuery(computersQuery);
  const [path, setPath] = useState(place?.path ?? "");
  const [backup, setBackup] = useState(place?.backup_path ?? "");
  const [computer, setComputer] = useState(place?.computer ?? "");
  const [error, setError] = useState("");
  const save = async () => {
    const next = { path: path.trim(), backup_path: backup.trim(), computer: computer.trim() };
    if (!next.path) return;
    if (places.some((p) => p !== place && p.path.toLowerCase() === next.path.toLowerCase())) return setError(t("settings:places.there"));
    try {
      await savePlaces(place ? places.map((p) => (p === place ? next : p)) : [...places, next]);
      notify(t(place ? "settings:places.saved" : "settings:places.added"));
      onDone();
    } catch (e) { setError((e as Error).message); }
  };
  const optional = (name: string, note: string) => <span>{name} <span className="font-normal text-muted">({note})</span></span>;
  return (
    <form className="mt-3 space-y-2 rounded-md border border-bd p-3" onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <Field label={t("settings:places.path")}><Input value={path} spellCheck={false} placeholder={"/mnt/pc-users, \\\\nas\\share"} onChange={(e) => setPath(e.target.value)} className="font-mono" /></Field>
      <Field label={optional(t("settings:places.backup"), t("settings:places.backupNote"))}><Input value={backup} spellCheck={false} placeholder={"C:\\Users"} onChange={(e) => setBackup(e.target.value)} className="font-mono" /></Field>
      <Field label={optional(t("settings:places.computer"), t("settings:places.computerNote"))}><Input value={computer} list="disk-place-computers" placeholder={t("settings:places.any")} onChange={(e) => setComputer(e.target.value)} /></Field>
      <datalist id="disk-place-computers">{computers.map((c) => <option key={c} value={c}>{c}</option>)}</datalist>
      <Note>{t("settings:places.example")}</Note>
      {error && <p role="alert" className="text-xs text-danger">{error}</p>}
      <div className="flex justify-end gap-2"><Button onClick={onDone}>{t("common:cancel")}</Button><Button type="submit" look="primary" disabled={!path.trim()}>{t("settings:save")}</Button></div>
    </form>
  );
}

/** Network shares and mounted folders to compare with the backups, beside this computer's own drives. */
export function DiskPlaces() {
  const { t } = useTranslation("settings");
  const saved = usePref("disk_paths");
  const places = (Array.isArray(saved) ? saved : []).filter((p): p is DiskPlace => !!(p as DiskPlace | null)?.path);
  const [open, setOpen] = useState<DiskPlace | "new" | null>(null);
  const remove = (place: DiskPlace) => void savePlaces(places.filter((p) => p !== place)).then(() => notify(t("places.removed")), notifyFailure);
  return (
    <div className="space-y-4 border-t border-bd-soft pt-4">
      <Row name="disk_places" below={(
        <>
          {!places.length && open === null && <Note className="mt-2">{t("places.none")}</Note>}
          {places.map((place) => (
            <div key={place.path} className="mt-2 flex items-center gap-2 text-xs">
              <Folder size={15} className="shrink-0 text-muted" />
              <div className="min-w-0 flex-1">
                <p className="truncate font-mono" title={place.path}>{place.path}</p>
                {place.backup_path && <p className="truncate text-muted" title={place.backup_path}>{t(place.computer ? "places.asOn" : "places.as", { path: place.backup_path, computer: place.computer })}</p>}
              </div>
              <Button look="quiet" onClick={() => setOpen(place)}>{t("places.edit")}</Button><Button look="quiet" onClick={() => remove(place)}>{t("places.remove")}</Button>
            </div>
          ))}
          <Between>{open !== null && <PlaceForm key={open === "new" ? "" : open.path} place={open === "new" ? null : open} places={places} onDone={() => setOpen(null)} />}</Between>
        </>
      )}>
        <SetButton disabled={open !== null} data-testid="add-place" onClick={() => setOpen("new")}>{t("places.add")}</SetButton>
      </Row>
      <Row name="disk_show_local" />
    </div>
  );
}
