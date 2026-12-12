import { createContext, useContext } from "react";

/** Narrows the list from the summary line: only issues, only PRs, or only review requests. */
export type ListFilter = "all" | "issues" | "prs" | "reviews";

export interface ListState {
  virtualize: boolean;
  filter: ListFilter;
  setFilter: (filter: ListFilter) => void;
  /** The one expanded row across all sections. */
  open: string | null;
  setOpen: (key: string | null) => void;
  /** The row selected via keyboard (or last clicked). */
  selected: string | null;
  setSelected: (key: string | null) => void;
  /** Items removed locally (e.g. just merged) until the next reload drops them. */
  hidden: ReadonlySet<string>;
  /** Items fading out before they are hidden. */
  leaving: ReadonlySet<string>;
  hide: (id: string) => void;
  /** Brings a hidden item back (undo). */
  show: (id: string) => void;
}

export const ListContext = createContext<ListState>({
  virtualize: false,
  filter: "all",
  setFilter: () => {},
  open: null,
  setOpen: () => {},
  selected: null,
  setSelected: () => {},
  hidden: new Set(),
  leaving: new Set(),
  hide: () => {},
  show: () => {},
});

export function useList() {
  return useContext(ListContext);
}
