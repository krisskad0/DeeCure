// SPDX-License-Identifier: Apache-2.0
// After an update the open window still runs the old version. It finds out and opens the new
// one by itself, on the same page, but never while a fix is open.
// Spec: docs/02-architecture/updates.md

import { useEffect, useRef } from "react";
import { appReplaced, restartApp } from "../api";
import { useToast } from "./Toast";

/** How often to look while nothing else asks: about once a minute. */
export const RESTART_CHECK_MS = 60_000;
/** How long the message shows before the new version opens. */
export const RESTART_DELAY_MS = 2000;
const PLACE_KEY = "deecure.reopenPlace";
/** A saved page older than this is from a restart that did not happen. */
const PLACE_FRESH_MS = 60_000;

/** The new version opens on this page: called just before the restart. */
export function rememberPlace(now = Date.now()): void {
  try {
    window.localStorage.setItem(PLACE_KEY, JSON.stringify({ hash: window.location.hash, at: now }));
  } catch {
    // Without storage it opens on the first page, which is fine.
  }
}

/** At start: go back to the page saved just before a restart. Called once, before the first draw. */
export function restorePlace(now = Date.now()): void {
  try {
    const saved = window.localStorage.getItem(PLACE_KEY);
    window.localStorage.removeItem(PLACE_KEY);
    if (!saved) return;
    const { hash, at } = JSON.parse(saved) as { hash?: unknown; at?: unknown };
    if (typeof hash === "string" && hash.startsWith("#") && typeof at === "number" && now - at < PLACE_FRESH_MS) {
      window.location.hash = hash;
    }
  } catch {
    // A broken value only means the first page.
  }
}

/**
 * Looks now, on focus, and once a minute whether an update replaced the program. If so, says
 * "DeeCure was updated. Opening the new version..." and restarts after 2 s. `busy` (a fix is
 * open) waits: the look runs again as soon as it closes.
 */
export function useRestartAfterUpdate(busy: boolean): void {
  const toast = useToast();
  // Once it started (or failed), it does not start again in this window.
  const started = useRef(false);

  useEffect(() => {
    if (busy) return;
    let gone = false;
    let timer: number | undefined;
    const look = async () => {
      if (started.current) return;
      const replaced = await appReplaced().catch(() => false);
      // A fix opened while it looked: this effect is gone, and the next one looks again.
      if (!replaced || gone || started.current) return;
      started.current = true;
      toast("DeeCure was updated. Opening the new version...");
      timer = window.setTimeout(() => {
        timer = undefined;
        rememberPlace();
        restartApp().catch(() => toast("DeeCure was updated. Close it and open it again to use the new version."));
      }, RESTART_DELAY_MS);
    };
    const onLook = () => void look();
    onLook();
    const every = window.setInterval(onLook, RESTART_CHECK_MS);
    window.addEventListener("focus", onLook);
    return () => {
      gone = true;
      window.clearInterval(every);
      window.removeEventListener("focus", onLook);
      // A fix opened in the 2 seconds: no restart now, look again when it closes.
      if (timer !== undefined) {
        window.clearTimeout(timer);
        started.current = false;
      }
    };
  }, [busy, toast]);
}
