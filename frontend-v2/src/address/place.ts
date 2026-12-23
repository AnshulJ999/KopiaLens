import { useParams } from "@tanstack/react-router";

/** The open repository and tab, for what isn't part of a screen: panels, dialogs, notices. */
export function useOpenPlace(): { repo: string; tab: string } {
  const { repo = "", tab = "" } = useParams({ strict: false });
  return { repo, tab };
}
