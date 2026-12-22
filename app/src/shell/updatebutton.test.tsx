// SPDX-License-Identifier: Apache-2.0
// The update button in the top bar: only while an update is ready, one click installs it.

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FixPlan, UpdateStatus } from "../api";
import { FixContext } from "./FixDrawer";
import { TasksProvider } from "./Tasks";
import { UPDATE_ACTION, UpdateButton } from "./UpdateButton";

const PLAN: FixPlan = {
  action: UPDATE_ACTION,
  title: "Update DeeCure",
  subtitle: "DeeCure 0.1.0-alpha.14 to 0.1.0-alpha.15",
  steps: [{ id: "update", title: "Install DeeCure 0.1.0-alpha.15", description: "", undo: "none", checked: true, command: "sudo apt-get install ./deecure.deb", call: { op: "install_update", version: "0.1.0-alpha.15" } }],
};

let status: Partial<UpdateStatus> = {};
const applied = vi.fn();

vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("../api", async (orig) => ({
  ...(await orig<typeof import("../api")>()),
  getUpdateStatus: () =>
    Promise.resolve({
      settings: { check: "daily", channel: "prerelease", auto: false },
      current: "0.1.0-alpha.14",
      available: true,
      latest: { version: "0.1.0-alpha.15", prerelease: true, url: "", notes: "" },
      from_apt: false,
      auto_ready: false,
      ...status,
    }),
  getFixPlan: () => Promise.resolve(PLAN),
  // It keeps running: the button then shows how far it is.
  applyFix: (_plan: FixPlan, chosen: string[]) => {
    applied(chosen);
    return new Promise(() => undefined);
  },
  getHelperStatus: () => Promise.resolve(true),
}));

const openFix = vi.fn();
const wrap = ({ children }: { children: ReactNode }) => (
  <FixContext.Provider value={openFix}>
    <TasksProvider>{children}</TasksProvider>
  </FixContext.Provider>
);
const setAccess = (level: "basic" | "full") => window.localStorage.setItem("deecure.access", JSON.stringify(level));

afterEach(() => {
  cleanup();
  localStorage.clear();
  status = {};
  openFix.mockClear();
  applied.mockClear();
});

describe("update button", () => {
  it("is hidden when there is no update, or when Software Updater updates DeeCure", async () => {
    for (const s of [{ available: false, latest: undefined }, { from_apt: true }]) {
      status = s;
      const view = render(<UpdateButton onOpenTask={() => undefined} />, { wrapper: wrap });
      // Give the status time to load, then make sure nothing appeared.
      await new Promise((r) => setTimeout(r, 20));
      expect(screen.queryByRole("button")).toBeNull();
      view.unmount();
    }
  });

  it("installs at once on a click, opens the task, and shows how far it is", async () => {
    setAccess("full");
    const open = vi.fn();
    render(<UpdateButton onOpenTask={open} />, { wrapper: wrap });
    const button = await screen.findByRole("button", { name: "Update" });
    expect(button.getAttribute("title")).toBe("Install DeeCure 0.1.0-alpha.15 now (you are on 0.1.0-alpha.14)");
    fireEvent.click(button);
    await waitFor(() => expect(applied).toHaveBeenCalledWith(["update"]));
    expect(open).toHaveBeenCalledWith(expect.objectContaining({ action: UPDATE_ACTION, subject: "0.1.0-alpha.15" }));
    expect(openFix).not.toHaveBeenCalled();
    // While it installs: "Updating 0%", and a click shows the task again.
    fireEvent.click(await screen.findByRole("button", { name: "Updating 0%" }));
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("in Basic access it opens the fix drawer, which says how to allow admin steps", async () => {
    setAccess("basic");
    render(<UpdateButton onOpenTask={() => undefined} />, { wrapper: wrap });
    fireEvent.click(await screen.findByRole("button", { name: /Update/ }));
    expect(openFix).toHaveBeenCalledWith(UPDATE_ACTION, "0.1.0-alpha.15");
    expect(applied).not.toHaveBeenCalled();
  });
});
