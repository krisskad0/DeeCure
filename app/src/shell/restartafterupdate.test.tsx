// SPDX-License-Identifier: Apache-2.0
// After an update, the open window opens the new version by itself, on the same page, but
// never while a fix is open.

import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RESTART_DELAY_MS, rememberPlace, restorePlace, useRestartAfterUpdate } from "./restartAfterUpdate";
import { ToastProvider } from "./Toast";

let replaced = false;
const restartApp = vi.fn(() => Promise.resolve());
vi.mock("../api", () => ({
  appReplaced: () => Promise.resolve(replaced),
  restartApp: () => restartApp(),
}));

function Shell({ busy }: { busy: boolean }) {
  useRestartAfterUpdate(busy);
  return null;
}
const shell = (busy: boolean) => (
  <ToastProvider>
    <Shell busy={busy} />
  </ToastProvider>
);
// Lets the look (a promise) finish.
const settle = () => act(async () => await Promise.resolve());

beforeEach(() => {
  vi.useFakeTimers();
  replaced = false;
  restartApp.mockClear();
  window.location.hash = "";
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  localStorage.clear();
});

describe("restart after an update", () => {
  it("does nothing while the program was not replaced", async () => {
    render(shell(false));
    await settle();
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS * 2));
    expect(restartApp).not.toHaveBeenCalled();
    expect(screen.queryByText(/Opening the new version/)).toBeNull();
  });

  it("says so, saves the page, and restarts after 2 seconds", async () => {
    replaced = true;
    window.location.hash = "#/settings/updates";
    render(shell(false));
    await settle();
    expect(screen.getByText("DeeCure was updated. Opening the new version...")).toBeTruthy();
    expect(restartApp).not.toHaveBeenCalled();
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS));
    expect(restartApp).toHaveBeenCalledTimes(1);
    expect(JSON.parse(localStorage.getItem("deecure.reopenPlace") ?? "{}").hash).toBe("#/settings/updates");
  });

  it("waits while a fix is open and restarts once it closes", async () => {
    replaced = true;
    const view = render(shell(true));
    await settle();
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS * 2));
    expect(restartApp).not.toHaveBeenCalled();
    view.rerender(shell(false));
    await settle();
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS));
    expect(restartApp).toHaveBeenCalledTimes(1);
  });

  it("a fix opened in the 2 seconds stops the restart until it closes", async () => {
    replaced = true;
    const view = render(shell(false));
    await settle();
    view.rerender(shell(true));
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS * 2));
    expect(restartApp).not.toHaveBeenCalled();
    view.rerender(shell(false));
    await settle();
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS));
    expect(restartApp).toHaveBeenCalledTimes(1);
  });

  it("says to open it again when the restart fails", async () => {
    replaced = true;
    restartApp.mockImplementationOnce(() => Promise.reject(new Error("no")));
    render(shell(false));
    await settle();
    await act(async () => vi.advanceTimersByTime(RESTART_DELAY_MS));
    await settle();
    expect(screen.getByText(/Close it and open it again/)).toBeTruthy();
  });
});

describe("the page after the restart", () => {
  it("opens on the saved page once", () => {
    window.location.hash = "#/containers/list";
    rememberPlace(1000);
    window.location.hash = "";
    restorePlace(2000);
    expect(window.location.hash).toBe("#/containers/list");
    expect(localStorage.getItem("deecure.reopenPlace")).toBeNull();
  });

  it("ignores a page saved long ago (a restart that did not happen)", () => {
    window.location.hash = "#/containers/list";
    rememberPlace(1000);
    window.location.hash = "";
    restorePlace(1000 + 120_000);
    expect(window.location.hash).toBe("");
    expect(localStorage.getItem("deecure.reopenPlace")).toBeNull();
  });
});
