import { say } from "@/text/text";
import { count } from "./format";

/** "438 files"; nothing where the number isn't known. */
export const filesText = (files: number | null | undefined): string | undefined => (files === null || files === undefined ? undefined : say({ key: "files:count", values: { count: files, shown: count(files) } }));
