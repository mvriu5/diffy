"use client";

import { useSyncExternalStore, type ReactNode } from "react";
import { createPortal } from "react-dom";

const SLOT_ID = "header-actions";

/** Place in the layout header: pages put their actions here with <HeaderActions>. */
export function HeaderSlot({ className }: { className?: string }) {
  return <div id={SLOT_ID} className={className} />;
}

const noop = () => () => {};

/**
 * Renders a page's actions into the header bar. Being a portal, they keep the
 * page's context (live data, filters).
 */
export function HeaderActions({ children }: { children: ReactNode }) {
  const target = useSyncExternalStore(
    noop,
    () => document.getElementById(SLOT_ID),
    () => null,
  );
  return target ? createPortal(children, target) : null;
}
