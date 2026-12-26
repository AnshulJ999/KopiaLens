import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";
import { Toaster } from "sonner";
import "./index.css";
import "./text/i18n";
import { router } from "./address/router";
import { queryClient } from "./data/client";
import { followAddons } from "./look/addons";
import { askedDocs } from "./panels/help/openDocs";
import { startDesktop } from "./shell/desktop";
import { Starting } from "./shell/Starting";

const DocsWindow = lazy(() => import("./panels/help/docs/Docs").then((m) => ({ default: m.DocsWindow })));

// KopiaLens was updated under an open window: the parts it hasn't loaded yet are gone. Load the new
// page, but only once, so a build with a missing file can't reload forever.
window.addEventListener("vite:preloadError", (event) => {
  const last = Number(sessionStorage.getItem("kl-reloaded") ?? 0);
  if (Date.now() - last < 60_000) return;
  event.preventDefault();
  sessionStorage.setItem("kl-reloaded", String(Date.now()));
  location.reload();
});

startDesktop();
followAddons();
const docs = askedDocs();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      {docs ? <Suspense fallback={<Starting />}><DocsWindow start={docs} /></Suspense> : <RouterProvider router={router} />}
      <Toaster position="bottom-right" toastOptions={{ className: "!border-bd !bg-surface !text-fg" }} />
    </QueryClientProvider>
  </StrictMode>,
);
