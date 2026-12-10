// SPDX-License-Identifier: Apache-2.0
// Containers: the row drawer (start, stop, restart, logs), "Remove stopped", and the Docker service buttons.

import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ContainersInfo } from "../../api";
import { FIX_DONE_EVENT, FixContext } from "../../shell/FixDrawer";
import { ContainersImages, ContainersList, ContainersVolumes } from "./Containers";

const PG = "a".repeat(64);
const OLD = "b".repeat(64);
let info: ContainersInfo;

vi.mock("../../api", () => ({
  getInventory: () => Promise.resolve(info),
  getContainerLogs: (id: string) =>
    Promise.resolve({
      lines:
        id === PG
          ? [
              { at: Date.UTC(2026, 11, 9, 10, 0, 1), error: false, text: "database system is ready" },
              { at: Date.UTC(2026, 11, 9, 10, 0, 2), error: true, text: "WARNING: low disk" },
            ]
          : [],
    }),
  toAppError: (e: unknown) => ({ kind: "other", message: String(e) }),
}));

const opened: [string, string | undefined][] = [];
const page = (Page = ContainersList) =>
  render(
    <FixContext.Provider value={(action, subject) => opened.push([action, subject])}>
      <Page />
    </FixContext.Provider>,
  );

beforeEach(() => {
  opened.length = 0;
  info = {
    docker: "running",
    engine: { running: true, starts: "at_boot" },
    containers: [
      { id: PG, name: "pg-dev", image: "postgres:16", status: "Up 2 hours", state: "running", ports: [], cpu: "0.20%", memory: "142MiB" },
      { id: OLD, name: "old-api", image: "node:20", status: "Exited (0) 2 days ago", state: "exited", ports: [], volumes: ["pgdata"] },
    ],
    images: [
      { id: `sha256:${PG}`, repository: "postgres", tag: "16", size: "432MB", unique_size: "400MB", created: "3 weeks ago", containers: 1 },
      { id: `sha256:${OLD}`, repository: "python", tag: "3.11", size: "1GB", unique_size: "900MB", created: "5 months ago", containers: 0 },
    ],
    volumes: [
      { name: "pgdata", size: "980MB", links: 1 },
      { name: "spare", size: "64MB", links: 0 },
    ],
    networks: [
      { id: PG, name: "app_default", driver: "bridge", containers: ["pg-dev"], builtin: false },
      { id: OLD, name: "spare_net", driver: "bridge", containers: [], builtin: false },
      { id: "c".repeat(64), name: "bridge", driver: "bridge", containers: [], builtin: true },
    ],
    vms: [],
  };
});
afterEach(cleanup);

describe("Containers controls", () => {
  it("a running container: Restart and Stop, and its logs with error lines marked", async () => {
    page();
    fireEvent.click((await screen.findAllByText("pg-dev"))[0]);
    const dialog = await screen.findByRole("dialog", { name: "pg-dev" });
    expect(dialog.textContent).toContain("Restart…");
    expect(dialog.textContent).not.toContain("Start…");
    await waitFor(() => expect(screen.getByText("database system is ready")).toBeTruthy());
    expect(screen.getByText("WARNING: low disk").closest(".ct-log-err")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Stop…" }));
    expect(opened).toEqual([["containers.stop", PG]]);
  });

  it("a stopped container: Start, and a note when it wrote no logs", async () => {
    page();
    fireEvent.click((await screen.findAllByText("old-api"))[0]);
    const dialog = await screen.findByRole("dialog", { name: "old-api" });
    await screen.findByText("This container has not written any log lines.");
    expect(within(dialog).queryByRole("button", { name: "Restart…" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Start…" }));
    expect(opened).toEqual([["containers.start", OLD]]);
  });

  it("Remove stopped only when a container is stopped; Clean up Docker always", async () => {
    page();
    fireEvent.click(await screen.findByRole("button", { name: "Remove stopped (1)…" }));
    fireEvent.click(screen.getByRole("button", { name: "Clean up Docker…" }));
    expect(opened).toEqual([
      ["containers.remove_stopped", undefined],
      ["containers.clean_up", undefined],
    ]);
    cleanup();
    info = { ...info, containers: info.containers.filter((c) => c.state === "running") };
    page();
    await screen.findAllByText("pg-dev");
    expect(screen.queryByRole("button", { name: /Remove stopped/ })).toBeNull();
  });

  it("Docker running and starting at boot: Stop for now, or Turn off", async () => {
    page();
    fireEvent.click(await screen.findByRole("button", { name: "Stop Docker…" }));
    fireEvent.click(screen.getByRole("button", { name: "Turn off…" }));
    expect(opened).toEqual([
      ["containers.stop_docker", "now"],
      ["containers.stop_docker", "boot"],
    ]);
  });

  it("Docker stopped and off at boot: Start for now, or Turn on; no empty container list", async () => {
    info = { ...info, docker: "not running", engine: { running: false, starts: "off" }, containers: [] };
    page();
    fireEvent.click(await screen.findByRole("button", { name: "Start Docker…" }));
    fireEvent.click(screen.getByRole("button", { name: "Turn on…" }));
    expect(opened).toEqual([
      ["containers.start_docker", "now"],
      ["containers.start_docker", "boot"],
    ]);
    expect(screen.queryByText("Docker containers")).toBeNull();
  });

  it("Docker that starts when a program uses it: Turn off, and the subtitle says so", async () => {
    info = { ...info, engine: { running: true, starts: "on_use" } };
    page();
    await screen.findByText(/starts when a program uses it/);
    fireEvent.click(screen.getByRole("button", { name: "Turn off…" }));
    expect(opened).toEqual([["containers.stop_docker", "boot"]]);
  });

  it("Docker without a system service (Docker Desktop, rootless): no Docker buttons", async () => {
    info = { ...info, docker: "not running", engine: undefined, containers: [] };
    page();
    await screen.findByText("Docker is installed but its service is not running.");
    expect(screen.queryByRole("button", { name: "Start Docker…" })).toBeNull();
  });

  it("an image: Remove only when no container uses it", async () => {
    page(ContainersImages);
    fireEvent.click((await screen.findAllByText("python"))[0]);
    let dialog = await screen.findByRole("dialog", { name: "python:3.11" });
    expect(dialog.textContent).toContain("900MB");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove image…" }));
    expect(opened).toEqual([["containers.remove_image", `sha256:${OLD}`]]);
    fireEvent.click(screen.getAllByText("postgres")[0]);
    dialog = await screen.findByRole("dialog", { name: "postgres:16" });
    expect(dialog.textContent).toContain("pg-dev");
    expect(within(dialog).queryByRole("button", { name: "Remove image…" })).toBeNull();
  });

  it("a volume: Remove only when unused, with a warning that its data goes for good", async () => {
    page(ContainersVolumes);
    fireEvent.click((await screen.findAllByText("spare"))[0]);
    let dialog = await screen.findByRole("dialog", { name: "spare" });
    expect(dialog.textContent).toContain("deletes its data for good");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove volume…" }));
    expect(opened).toEqual([["containers.remove_volume", "spare"]]);
    fireEvent.click(screen.getAllByText("pgdata")[0]);
    dialog = await screen.findByRole("dialog", { name: "pgdata" });
    expect(dialog.textContent).toContain("old-api");
    expect(within(dialog).queryByRole("button", { name: "Remove volume…" })).toBeNull();
  });

  it("a network: Remove only for an unused one you made; Docker's own are explained", async () => {
    page();
    fireEvent.click((await screen.findAllByText("spare_net"))[0]);
    let dialog = await screen.findByRole("dialog", { name: "spare_net" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove network…" }));
    expect(opened).toEqual([["containers.remove_network", OLD]]);
    fireEvent.click(screen.getByText("bridge", { selector: "code" }));
    dialog = await screen.findByRole("dialog", { name: "bridge" });
    expect(dialog.textContent).toContain("Docker does not allow removing it");
    expect(within(dialog).queryByRole("button", { name: "Remove network…" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    fireEvent.click(screen.getAllByText("app_default")[0]);
    dialog = await screen.findByRole("dialog", { name: "app_default" });
    expect(within(dialog).queryByRole("button", { name: "Remove network…" })).toBeNull();
  });

  it("a stopped container shows Exited at once, before Docker is read again; a failed stop changes nothing", async () => {
    page();
    await screen.findAllByText("pg-dev");
    const done = (status: string) =>
      act(() => {
        window.dispatchEvent(new CustomEvent(FIX_DONE_EVENT, { detail: { action: "containers.stop", subject: PG, status } }));
      });
    done("failed");
    expect(screen.queryByText("Exited · just now")).toBeNull();
    done("succeeded");
    expect(await screen.findByText("Exited · just now")).toBeTruthy();
  });
});
