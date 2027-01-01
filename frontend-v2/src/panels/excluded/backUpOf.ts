import { queryClient } from "@/data/client";
import { listQuery } from "@/screens/excluded/data";
import { entryRow } from "@/screens/excluded/table";
import { notifyFailure } from "@/ui/notice";
import { showBackUp } from "./BackUp";

/** "Back this up" for something in a folder of this computer, from a page that doesn't list it the way Excluded does. */
export async function showBackUpOf(repo: string, folder: string, name: string): Promise<void> {
  try {
    const listing = await queryClient.fetchQuery(listQuery(repo, folder, ""));
    const entry = listing.items.find((e) => e.name === name);
    if (entry) showBackUp(repo, entryRow(folder, listing.backed_up_as ?? null, "", null)(entry));
  } catch (error) {
    notifyFailure(error);
  }
}
