import type { SearchView } from "./places";

/** Backblaze's names for its groups of files, in the order they are shown. */
export const CATEGORIES = [
  "everything", "video", "music", "pict", "docs", "spreadsheets", "presentations", "financial", "email", "zips", "browserfavorites", "other",
] as const;
type Category = (typeof CATEGORIES)[number];

// Backblaze keeps its own lists to itself, so these are the usual endings of each kind.
const ENDINGS: Partial<Record<Category, string>> = {
  video: "mp4,mkv,mov,avi,wmv,flv,m4v,mpg,mpeg,webm,3gp,m2ts,mts,vob,ogv,divx,rm,rmvb,asf,ts",
  music: "mp3,flac,wav,aac,m4a,ogg,wma,aiff,aif,alac,ape,opus,mid,midi,amr",
  pict: "jpg,jpeg,png,gif,bmp,tiff,tif,heic,heif,webp,raw,cr2,cr3,nef,arw,dng,orf,rw2,psd,svg,ico",
  docs: "pdf,doc,docx,txt,rtf,odt,pages,md,tex,wpd,epub,mobi,azw3",
  spreadsheets: "xls,xlsx,csv,ods,numbers,tsv",
  presentations: "ppt,pptx,odp,key",
  zips: "zip,rar,7z,gz,tar,bz2,xz,tgz,iso,cab,arj,z",
  email: "eml,msg,pst,ost,mbox",
};

/** The search that finds a group's files. "Other" is what none of the known endings covers. */
export const endingsOf = (id: Category): Partial<SearchView> =>
  (id === "other" ? { hide: Object.values(ENDINGS).join(",") } : ENDINGS[id] ? { ext: ENDINGS[id] } : {});
