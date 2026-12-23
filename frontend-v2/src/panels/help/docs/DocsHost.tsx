import { Suspense } from "react";
import { later } from "@/ui/later";
import { useOpenDocs } from "../openDocs";

const Docs = later(() => import("./Docs").then((m) => ({ default: m.Docs })));

/** The documentation over the app, while a page of it is open. */
export function DocsHost() {
  const open = useOpenDocs((s) => s.open);
  return open && <Suspense><Docs at={open} /></Suspense>;
}
