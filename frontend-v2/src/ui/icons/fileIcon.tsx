import { appUrl } from "@/boot";
import { extensionOf, nameOf } from "@/format/paths";
import { cn } from "@/ui/cn";
import "./files.gen.css";
import MATERIAL from "./material.gen.json";

/** One icon per kind of file in every set but Material, which goes by extension, file name or folder name. */
const KINDS = Object.entries({
  image: "jpg jpeg png gif webp heic heif avif jxl bmp tif tiff svg ico raw cr2 cr3 nef arw dng psd",
  audio: "mp3 flac wav m4a aac ogg opus wma aiff alac mid midi",
  video: "mp4 mkv mov avi wmv webm m4v mts m2ts ts flv mpg mpeg 3gp",
  zip: "zip 7z rar tar gz tgz bz2 xz zst cab lz4 lzma tbz2 txz",
  disk: "iso img vhd vhdx vmdk qcow2 dmg wim esd vdi",
  exe: "exe msi dll appimage deb rpm apk msix appx sys pkg",
  pdf: "pdf",
  doc: "doc docx rtf odt pages",
  sheet: "xls xlsx xlsm ods csv tsv numbers",
  slides: "ppt pptx odp key",
  db: "db sqlite sqlite3 mdb accdb dbf sql",
  font: "ttf otf woff woff2 fon",
  code: "py js ts jsx tsx json html htm css c cpp h hpp cs go rs java kt sh bat cmd ps1 xml yml yaml toml ini lua rb php",
  text: "txt md log nfo",
}).map(([kind, extensions]) => [kind, new Set(extensions.split(" "))] as const);

const kindOf = (name: string): string => {
  const extension = extensionOf(name).toLowerCase();
  return KINDS.find(([, extensions]) => extensions.has(extension))?.[0] ?? "";
};

const EMOJI: Record<string, string> = {
  "": "\u{1F4C4}", image: "\u{1F5BC}\uFE0F", audio: "\u{1F3B5}", video: "\u{1F3AC}", zip: "\u{1F4E6}", code: "\u{1F4BB}", text: "\u{1F4DD}",
  pdf: "\u{1F4D5}", doc: "\u{1F4C3}", sheet: "\u{1F4CA}", slides: "\u{1F4FD}\uFE0F", exe: "\u2699\uFE0F", disk: "\u{1F4BF}", db: "\u{1F5C4}\uFE0F", font: "\u{1F524}",
};

/** The generated file lists the names per icon, which is half the size of the other way around. */
const byName = (icons: Record<string, string>) => new Map(Object.entries(icons).flatMap(([icon, names]) => names.split("|").map((name) => [name, icon] as const)));
let material: { extensions: Map<string, string>; names: Map<string, string>; folders: Map<string, string> } | undefined;

function materialIcon(path: string, folder: boolean): string {
  material ??= { extensions: byName(MATERIAL.ext), names: byName(MATERIAL.names), folders: byName(MATERIAL.folders) };
  const name = nameOf(path).toLowerCase();
  if (folder) return material.folders.get(name) ?? MATERIAL.folder;
  const named = material.names.get(name);
  if (named) return named;
  // The longest extension first: "d.ts" before "ts".
  for (let at = name.indexOf("."); at >= 0; at = name.indexOf(".", at + 1)) {
    const icon = material.extensions.get(name.slice(at + 1));
    if (icon) return icon;
  }
  return MATERIAL.file;
}

/** The set chosen in Settings > Appearance, which the server stamps onto the page. */
const chosenSet = (): string => {
  const { dFileicons: tried, fileicons } = document.documentElement.dataset;
  return (tried !== "setting" && tried) || fileicons || "material";
};

interface FileIcon {
  className: string;
  style: Record<string, string>;
  emoji?: string | undefined;
}

const picture = (pack: string, file: string) => `url("${appUrl(`/static/vendor/icons/${pack}/${file}.svg`)}")`;

function iconOf(path: string, folder: boolean, set = chosenSet()): FileIcon {
  const kind = folder ? "folder" : kindOf(path);
  switch (set) {
    case "emoji": return { className: "kl-emoji", style: {}, emoji: folder ? "\u{1F4C1}" : EMOJI[kind] };
    case "fluent": return { className: "ic kl-picture", style: { "--icd": picture("fluent-emoji", folder ? "folder" : kind ? `file-${kind}` : "file") } };
    case "outline": return { className: cn(`ic ic-t-${folder ? "folder" : kind ? `file-${kind}` : "file"}`, folder ? "kl-folder" : "text-muted"), style: {} };
    case "filled": return { className: cn(`ic ic-tf-${folder ? "folder" : kind ? `file-${kind}` : "file"}`, folder && "kl-folder"), style: folder ? {} : { color: `var(--ft-${kind || "file"})` } };
    default: {
      const file = materialIcon(path, folder);
      const light = (MATERIAL.light as Record<string, string>)[file];
      return { className: "ic kl-picture", style: { "--icd": picture("material", file), ...(light && { "--icl": picture("material", light) }) } };
    }
  }
}

/** The icon in front of a file's or folder's name. `set`: from another set than the chosen one. */
export function ItemIcon({ path, folder, set }: { path: string; folder: boolean; set?: string }) {
  const { className, style, emoji } = iconOf(path, folder, set);
  return <span aria-hidden className={cn("shrink-0", className)} style={style}>{emoji}</span>;
}

/** The same as markup, for a table's cells. */
export function itemIconMarkup(path: string, folder: boolean): string {
  const { className, style, emoji = "" } = iconOf(path, folder);
  const css = Object.entries(style).map(([name, value]) => `${name}:${value.replaceAll('"', "'")}`).join(";");
  return `<i class="${className}" style="${css}" aria-hidden="true">${emoji}</i>`;
}
