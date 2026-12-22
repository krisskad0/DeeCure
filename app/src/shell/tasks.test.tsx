// SPDX-License-Identifier: Apache-2.0
// Background tasks: the progress maths, live output, and a fix that keeps running after its
// drawer is closed, shown in the dock and opened again from there.

import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FixPlan, FixRun } from "../api";
import { FixDrawer } from "./FixDrawer";
import { MAX_LINES, type Task, TaskDock, TasksProvider, nextProgress, taskLabel, taskPercent, withEvents } from "./Tasks";

const PLAN: FixPlan = {
  action: "packages.install_updates",
  title: "Install updates",
  subtitle: "3 packages",
  steps: [
    { id: "refresh", title: "Refresh the package lists", description: "", undo: "regenerates", checked: true, command: "sudo apt-get update", call: { op: "empty_trash" } },
    { id: "upgrade", title: "Install the updates", description: "", undo: "none", checked: true, command: "sudo apt-get upgrade", call: { op: "empty_trash" } },
  ],
};

const handlers: Record<string, (e: { payload: unknown }) => void> = {};
let finish: (run: { run: FixRun }) => void = () => undefined;
const applied = vi.fn();

vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, cb: (e: { payload: unknown }) => void) => {
    handlers[name] = cb;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("../api", async (orig) => ({
  ...(await orig<typeof import("../api")>()),
  getFixPlan: () => Promise.resolve(PLAN),
  applyFix: (_plan: FixPlan, chosen: string[], task: string) => {
    applied(chosen, task);
    return new Promise((resolve) => (finish = resolve));
  },
  getStatus: () => Promise.resolve({ generated_at: 0, findings: [] }),
  getHelperStatus: () => Promise.resolve(true),
}));

afterEach(cleanup);

const task = (over: Partial<Task> = {}): Task => ({
  id: "t1",
  action: PLAN.action,
  plan: PLAN,
  steps: PLAN.steps,
  results: [],
  lines: [],
  dropped: 0,
  state: "running",
  fixed: null,
  startedAt: 0,
  seen: false,
  ...over,
});

describe("task progress", () => {
  it("counts finished steps and the running step's own share", () => {
    expect(taskPercent(task())).toBe(0);
    const one = task({ results: [{ id: "refresh", title: "", ok: true, message: "" }] });
    expect(taskPercent(one)).toBe(50);
    // apt says the second step is 40% done: half of the task, plus 40% of the other half.
    const apt = { ...one, progress: nextProgress(undefined, "upgrade", "install", 40, "Unpacking curl") };
    expect(taskPercent(apt)).toBe(70);
    expect(taskLabel(apt)).toBe("Step 2 of 2: Unpacking curl");
    // Progress of another step does not count for this one.
    expect(taskPercent({ ...one, progress: nextProgress(undefined, "refresh", "install", 90, "") })).toBe(50);
    expect(taskLabel(one)).toBe("Step 2 of 2: Install the updates");
  });

  it("a download is the first half of a step, and progress never goes back", () => {
    let p = nextProgress(undefined, "s", "download", 50, "Retrieving file 1 of 2");
    expect(p.percent).toBe(25);
    p = nextProgress(p, "s", "install", 0, "Preparing");
    expect(p.percent).toBe(50);
    p = nextProgress(p, "s", "install", 100, "Done");
    expect(p.percent).toBe(100);
    // A second apt command in the same step starts at 0 again: the bar stays where it was.
    expect(nextProgress(p, "s", "install", 10, "x").percent).toBe(100);
    // A step with no download counts installing from 0 to 100.
    expect(nextProgress(p, "other", "install", 30, "").percent).toBe(30);
  });

  it("ends at 100% when it worked, and stops where a step failed", () => {
    const run: FixRun = { id: 1, action: PLAN.action, title: PLAN.title, started_at: 0, finished_at: 1, status: "succeeded", steps: [] };
    const ok = [
      { id: "refresh", title: "", ok: true, message: "" },
      { id: "upgrade", title: "", ok: true, message: "" },
    ];
    expect(taskPercent(task({ state: "finished", results: ok, run }))).toBe(100);
    expect(taskLabel(task({ state: "finished", results: ok, run }))).toBe("Done");
    const failed = [ok[0], { ...ok[1], ok: false }];
    expect(taskPercent(task({ state: "finished", results: failed, run: { ...run, status: "failed" } }))).toBe(50);
    expect(taskLabel(task({ state: "finished", results: failed, run: { ...run, status: "failed" } }))).toBe("A step failed");
    expect(taskLabel(task({ state: "error" }))).toBe("Could not run");
  });

  it("keeps each task's own output, the newest lines only, and each step once", () => {
    const many = Array.from({ length: MAX_LINES + 5 }, (_, i) => ({ task: "t1", step: "refresh", kind: "line" as const, text: `line ${i}` }));
    const other = { task: "t2", step: "x", kind: "line" as const, text: "not mine" };
    const done = { task: "t1", result: { id: "refresh", title: "", ok: true, message: "ok" } };
    const [t] = withEvents([task()], [...many, other], [done, done]);
    expect(t.lines.length).toBe(MAX_LINES);
    expect(t.dropped).toBe(5);
    expect(t.lines.at(-1)?.text).toBe(`line ${MAX_LINES + 4}`);
    expect(t.results.length).toBe(1);
    const untouched = task();
    expect(withEvents([untouched], [other], [])[0]).toBe(untouched);
  });
});

/** The parts of App that matter here: one drawer at a time, and the dock. */
function Harness() {
  const [fix, setFix] = useState<{ action: string; task?: string } | null>({ action: PLAN.action });
  return (
    <>
      {fix && <FixDrawer key={fix.task ?? fix.action} action={fix.action} task={fix.task} onTask={(t) => setFix((f) => (f ? { ...f, task: t } : f))} onClose={() => setFix(null)} />}
      <TaskDock onOpen={(t) => setFix({ action: t.action, task: t.id })} />
    </>
  );
}

describe("background tasks", () => {
  it("keeps running after the drawer closes, shows live output, and can be opened again", async () => {
    render(<Harness />, { wrapper: TasksProvider });
    await waitFor(() => expect(screen.getByText("Refresh the package lists")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(applied).toHaveBeenCalled());
    const id = applied.mock.calls[0][1] as string;

    // Live output and apt's progress arrive while the first step runs.
    act(() => {
      handlers["fix-output"]({ payload: { task: id, step: "refresh", kind: "line", text: "$ /usr/bin/apt-get update" } });
      handlers["fix-output"]({ payload: { task: id, step: "refresh", kind: "line", text: "Hit:1 http://archive.ubuntu.com noble InRelease" } });
      handlers["fix-output"]({ payload: { task: id, step: "refresh", kind: "progress", phase: "download", percent: 50, text: "Retrieving file 1 of 2" } });
    });
    await waitFor(() => expect(screen.getByText("Hit:1 http://archive.ubuntu.com noble InRelease")).toBeTruthy());
    expect(screen.getByText("Retrieving file 1 of 2", { exact: false })).toBeTruthy();
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("13");

    // Close it: the fix goes on, and the dock shows it. The rest of the window can be used.
    fireEvent.click(screen.getAllByRole("button", { name: "Run in the background" })[0]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByText("Install updates")).toBeTruthy();
    expect(screen.getByText("13%")).toBeTruthy();

    // The first step ends and the second one prints.
    act(() => {
      handlers["fix-progress"]({ payload: { task: id, result: { id: "refresh", title: "Refresh the package lists", ok: true, message: "Reading package lists... Done" } } });
      handlers["fix-output"]({ payload: { task: id, step: "upgrade", kind: "line", text: "Setting up curl" } });
    });
    await waitFor(() => expect(screen.getByText("50%")).toBeTruthy());
    fireEvent.click(screen.getByTitle("Show details and output"));
    await waitFor(() => expect(screen.getByRole("dialog")).toBeTruthy());
    expect(screen.getByText("Setting up curl")).toBeTruthy();
    expect(screen.getByText("✓ Reading package lists... Done")).toBeTruthy();
    // The task shown in the drawer is not also in the dock.
    expect(screen.queryByTitle("Show details and output")).toBeNull();

    // Close it again, then it finishes in the background: the dock says so.
    fireEvent.click(screen.getAllByRole("button", { name: "Run in the background" })[0]);
    await act(async () => {
      finish({
        run: {
          id: 9,
          action: PLAN.action,
          title: PLAN.title,
          started_at: 0,
          finished_at: 1,
          status: "succeeded",
          steps: [
            { id: "refresh", title: "Refresh the package lists", ok: true, message: "Done" },
            { id: "upgrade", title: "Install the updates", ok: true, message: "3 upgraded" },
          ],
        },
      });
    });
    await waitFor(() => expect(screen.getByText("Done")).toBeTruthy());
    // Dismissed, it leaves the dock.
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText("Install updates")).toBeNull();
  });
});
