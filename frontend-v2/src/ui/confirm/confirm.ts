import type { ReactNode } from "react";
import { create } from "zustand";

/**
 * A question before something happens. A sentence is enough for a small thing; for anything that
 * deletes or takes long, the facts it was decided on come with it.
 */
export interface Question {
  title: string;
  body?: string;
  facts?: readonly (readonly [name: string, value: ReactNode])[];
  /** What changes the decision: that it can't be undone, that it takes hours. */
  callout?: string;
  calloutDanger?: boolean;
  note?: string;
  /** The kopia command that does the same, offered for copying. */
  command?: string;
  /** Says what happens, with its count: "Delete 3 snapshots". Never "OK". */
  confirm: string;
  /** Red, and only a click confirms it, never Enter. */
  danger?: boolean;
  /** A word to type first. Kept for the one action that deletes a folder's whole history. */
  typed?: string;
  input?: { label: string; value?: string; placeholder?: string; type?: "text" | "number" | "password" | "datetime-local"; min?: number | string };
  offerDontAsk?: boolean;
}

export interface Answer {
  value: string;
  dontAsk: boolean;
}

export interface Asked {
  question: Question;
  id: number;
  /** When it opened, so the keypress that opened it can't answer it too. */
  at: number;
  resolve: (answer: Answer | null) => void;
}

export const useAsked = create<{ asked: Asked | null }>()(() => ({ asked: null }));
let asked = 0;

/** Asks, and resolves with the answer, or null when it was cancelled. */
export function ask(question: Question): Promise<Answer | null> {
  return new Promise((resolve) => {
    useAsked.getState().asked?.resolve(null);
    useAsked.setState({ asked: { question, id: ++asked, at: Date.now(), resolve } });
  });
}
