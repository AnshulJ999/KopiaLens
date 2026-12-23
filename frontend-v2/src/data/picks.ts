import { create } from "zustand";

/** Snapshots the list should pick, by repository. A new object each time, so asking twice works twice. */
export const usePicks = create<Readonly<Record<string, { ids: readonly string[] }>>>()(() => ({}));

/** What was picked is being changed or deleted. A list waits while rows are picked, so without this it would keep showing them as they were. */
export const letGo = (repo: string): void => usePicks.setState({ [repo]: { ids: [] } });
