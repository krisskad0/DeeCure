// SPDX-License-Identifier: Apache-2.0
// The fix drawer: preview, untick a step, apply, and check the finding is gone.

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FixPlan } from "../api";
import { CLOSE_AFTER_MS, FIX_CHECKED_EVENT, FixDrawer } from "./FixDrawer";
import { TasksProvider } from "./Tasks";
import { callIsAdmin } from "../api";

const PLAN: FixPlan = {
  action: "storage.free_space",
  title: "Free up disk space",
  subtitle: "Main disk ( / )",
  rule: "storage.root_almost_full",
  steps: [
    { id: "trash", title: "Empty Trash", description: "312 files", size: 2.1e9, undo: "none", checked: true, command: "gio trash --empty", call: { op: "empty_trash" } },
    { id: "apt", title: "Clean APT package cache", description: "61 files", size: 4e8, undo: "regenerates", checked: true, command: "sudo apt-get clean", call: { op: "clean_apt_cache" } },
  ],
};
const applied = vi.fn();
/** What the agent answers after the fix: the finding is gone unless a test says otherwise. */
const status = vi.fn(() => Promise.resolve({ generated_at: 0, findings: [] as { rule: string; subject?: string }[] }));

vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("../api", async (orig) => ({
  ...(await orig<typeof import("../api")>()),
  getFixPlan: () => Promise.resolve(PLAN),
  applyFix: (plan: FixPlan, chosen: string[]) => {
    applied(chosen);
    return Promise.resolve({ run: { id: 7, action: plan.action, title: plan.title, started_at: 0, finished_at: 1, status: "succeeded", steps: chosen.map((id) => ({ id, title: id, ok: true, message: "done" })) } });
  },
  getStatus: () => status(),
  getHelperStatus: () => Promise.resolve(true),
}));

const setAccess = (level: "basic" | "full") => window.localStorage.setItem("deecure.access", JSON.stringify(level));

afterEach(cleanup);

describe("fix drawer", () => {
  it("previews, lets steps be unticked, applies the rest, and verifies", async () => {
    setAccess("full");
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const done = vi.fn();
    window.addEventListener(FIX_CHECKED_EVENT, done);
    render(<FixDrawer action="storage.free_space" onClose={() => undefined} />, { wrapper: TasksProvider });
    await waitFor(() => expect(screen.getByText("Empty Trash")).toBeTruthy());
    expect(screen.getByText("Irreversible")).toBeTruthy();
    expect(screen.getByText("Admin")).toBeTruthy();
    expect(screen.getByText("Admin steps ask for your password once each")).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: "Clean APT package cache" }));
    expect(screen.getByText("No password needed")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Apply · frees 2.0 GB/ }));
    await vi.advanceTimersByTimeAsync(3000);
    vi.useRealTimers();
    await waitFor(() => expect(screen.getByText("DeeCure checked again: the issue is gone.")).toBeTruthy());
    expect(applied).toHaveBeenCalledWith(["trash"]);
    expect(done).toHaveBeenCalled();
    window.removeEventListener(FIX_CHECKED_EVENT, done);
  });

  it("a quick container fix closes by itself after it worked; other fixes wait for Close", async () => {
    setAccess("full");
    for (const [action, closes] of [
      ["containers.stop", true],
      ["storage.free_space", false],
    ] as const) {
      const close = vi.fn();
      render(<FixDrawer action={action} onClose={close} />, { wrapper: TasksProvider });
      await waitFor(() => expect(screen.getByText("Empty Trash")).toBeTruthy());
      fireEvent.click(screen.getByRole("button", { name: /Apply/ }));
      // The finding check waits 2.5 s, then "Done" stays for CLOSE_AFTER_MS.
      await waitFor(() => expect(screen.getByText(/^Done/)).toBeTruthy(), { timeout: 5000 });
      await new Promise((r) => setTimeout(r, CLOSE_AFTER_MS + 300));
      expect(close.mock.calls.length > 0, action).toBe(closes);
      cleanup();
    }
  }, 20_000);

  it("knows which steps run as you and which need the password", () => {
    for (const op of ["start_container", "stop_container", "restart_container", "remove_container", "remove_image", "remove_volume", "remove_network", "docker_prune_networks", "set_battery_saver", "set_screen_idle", "set_battery_idle_sleep", "set_keyboard_backlight", "set_radio", "set_wifi_power_save", "update_firmware", "set_power_profile"]) {
      expect(callIsAdmin({ op }), op).toBe(false);
    }
    expect(callIsAdmin({ op: "remove_unused_flatpaks", system: false })).toBe(false);
    expect(callIsAdmin({ op: "remove_unused_flatpaks", system: true })).toBe(true);
    expect(callIsAdmin({ op: "install_flatpak_runtime", system: false })).toBe(false);
    expect(callIsAdmin({ op: "install_flatpak_runtime", system: true })).toBe(true);
    expect(callIsAdmin({ op: "restore_packages" })).toBe(true);
    expect(callIsAdmin({ op: "fix_home_ownership" })).toBe(true);
    expect(callIsAdmin({ op: "clean_apt_cache" })).toBe(true);
    expect(callIsAdmin({ op: "set_docker" })).toBe(true);
    expect(callIsAdmin({ op: "set_charge_limits" })).toBe(true);
  });

  it("looks again a few times before saying the problem is still there", async () => {
    setAccess("full");
    const open = { generated_at: 0, findings: [{ rule: "storage.root_almost_full" }] };
    // The agent's next check takes a while: the finding is still open at the first two looks.
    status.mockResolvedValueOnce(open).mockResolvedValueOnce(open);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<FixDrawer action="storage.free_space" onClose={() => undefined} />, { wrapper: TasksProvider });
    await waitFor(() => expect(screen.getByText("Empty Trash")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: /Apply/ }));
    await vi.advanceTimersByTimeAsync(7000);
    vi.useRealTimers();
    await waitFor(() => expect(screen.getByText("DeeCure checked again: the issue is gone.")).toBeTruthy());
    // Still open after every look: then it says so.
    cleanup();
    status.mockResolvedValue(open);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<FixDrawer action="storage.free_space" onClose={() => undefined} />, { wrapper: TasksProvider });
    await waitFor(() => expect(screen.getByText("Empty Trash")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: /Apply/ }));
    await vi.advanceTimersByTimeAsync(9000);
    vi.useRealTimers();
    await waitFor(() => expect(screen.getByText("Done, but the problem is still there")).toBeTruthy());
    status.mockReset();
    status.mockImplementation(() => Promise.resolve({ generated_at: 0, findings: [] }));
  });

  it("in Basic access, admin steps are locked and the rest still works", async () => {
    setAccess("basic");
    applied.mockClear();
    render(<FixDrawer action="storage.free_space" onClose={() => undefined} />, { wrapper: TasksProvider });
    await waitFor(() => expect(screen.getByText("Some steps need Full access")).toBeTruthy());
    const apt = screen.getByRole("checkbox", { name: "Clean APT package cache" }) as HTMLInputElement;
    expect(apt.disabled).toBe(true);
    expect(apt.checked).toBe(false);
    expect(screen.getByText("No password needed")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Apply · frees 2.0 GB/ }));
    await waitFor(() => expect(applied).toHaveBeenCalledWith(["trash"]));
  });
});
