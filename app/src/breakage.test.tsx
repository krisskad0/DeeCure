// SPDX-License-Identifier: Apache-2.0
// The system-breakage catalog: every area rule is real, "just before" picks the closest change,
// and Overview › System Check shows a tick or the problems for each area.

import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Finding, HistoryEvent, StatusReport } from "./api";
import { BREAKAGE_AREAS, changesBefore, gapWords, isBreakageRule } from "./breakage";
import { OverviewSystemCheck } from "./pages/overview/SystemCheck";

const nodeFs = "node:fs";
const fs = (await import(/* @vite-ignore */ nodeFs)) as { readdirSync(path: string): string[]; readFileSync(path: string, encoding: string): string };
import { UiContext } from "./ui";

const NOW = 1_800_000_000_000;

vi.mock("./api", async (orig) => ({
  ...(await orig<typeof import("./api")>()),
  getEvents: () =>
    Promise.resolve({
      events: [
        { id: 1, kind: "package_removed", at: NOW - 12 * 60_000, title: "python3 removed", source: "dpkg" },
        { id: 2, kind: "package_installed", at: NOW - 50 * 60_000, title: "htop installed", source: "dpkg" },
      ],
      truncated: false,
    }),
  getInventory: () => Promise.resolve(null),
}));

afterEach(cleanup);

const event = (at: number, title: string): HistoryEvent => ({ id: at, kind: "package_removed", at, title, source: "dpkg" });
const finding = (rule: string, severity: Finding["severity"], title: string): Finding => ({
  rule,
  severity,
  title,
  explain: "Because.",
  state: "open",
  first_seen: NOW,
  last_seen: NOW,
});

describe("system-breakage catalog", () => {
  it("lists only rules that exist in rules/, each once", () => {
    const ids = new Set(
      fs
        .readdirSync("../rules")
        .filter((d) => !d.includes("."))
        .flatMap((d) => fs.readdirSync(`../rules/${d}`).map((f) => fs.readFileSync(`../rules/${d}/${f}`, "utf8").match(/^id: (\S+)/m)?.[1])),
    );
    const listed = BREAKAGE_AREAS.flatMap((a) => a.rules);
    expect(new Set(listed).size).toBe(listed.length);
    for (const rule of listed) expect(ids.has(rule), rule).toBe(true);
    expect(isBreakageRule("packages.python_missing")).toBe(true);
    expect(isBreakageRule("power.battery_worn")).toBe(false);
  });

  it("finds the change just before a problem, closest first", () => {
    const list = changesBefore([event(NOW - 2 * 3_600_000, "too old"), event(NOW - 50 * 60_000, "htop"), event(NOW - 12 * 60_000, "python3 removed")], NOW);
    expect(list.map((e) => e.title)).toEqual(["python3 removed", "htop"]);
    expect(gapWords(NOW - 12 * 60_000, NOW)).toBe("12 minutes before");
    expect(gapWords(NOW - 60_000, NOW)).toBe("1 minute before");
    expect(gapWords(NOW, NOW)).toBe("just before");
  });

  it("System Check shows a tick for each area, or its problems and what changed before", async () => {
    const report: StatusReport = {
      generated_at: NOW,
      checked_at: NOW,
      findings: [finding("packages.python_missing", "critical", "The system Python is missing")],
    };
    render(
      <UiContext.Provider value={{ mode: "advanced", range: "24h" }}>
        <OverviewSystemCheck report={report} error={null} now={NOW} />
      </UiContext.Provider>,
    );
    expect(screen.getByText("Core packages")).toBeTruthy();
    expect(screen.getAllByText("Nothing broken").length).toBe(BREAKAGE_AREAS.length - 1);
    expect(screen.getAllByText("The system Python is missing").length).toBe(2);
    await waitFor(() => expect(screen.getByText("python3 removed")).toBeTruthy());
    expect(screen.getByText(/12 minutes before/)).toBeTruthy();
  });
});
