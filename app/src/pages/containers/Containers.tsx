// SPDX-License-Identifier: Apache-2.0
// Containers & VMs › Containers, Images, Volumes, Virtual Machines
// (docs/03-ui-design/05-pages/12-containers.md), with real data. Every change (start, stop,
// restart, remove a container, image, volume, or network, clean up, start or stop Docker)
// goes through the fix drawer.

import { useEffect, useRef, useState } from "react";
import { KeyValueList } from "../../components/KeyValueList";
import { atLeast, useUi } from "../../ui";
import { type ContainersInfo, getContainerLogs, getInventory } from "../../api";
import { Drawer } from "../../shell/Drawer";
import { AlertBanner } from "../../components/AlertBanner";
import { type Column, DataTable } from "../../components/DataTable";
import { Icon } from "../../components/Icon";
import { KpiRow } from "../../components/KpiTile";
import { Panel } from "../../components/Panel";
import { ShowAll } from "../../components/ShowAll";
import { StatusBadge } from "../../components/StatusBadge";
import { BarList } from "../../components/charts/BarList";
import { Donut } from "../../components/charts/Donut";
import { bytes } from "../../metrics";
import { useLive } from "../../useLive";
import { NoData } from "../NoData";
import { Button } from "../../components/Button";
import { FIX_DONE_EVENT, type FixDone, useFix } from "../../shell/FixDrawer";

type Container = ContainersInfo["containers"][number];
type Image = ContainersInfo["images"][number];
type Volume = ContainersInfo["volumes"][number];
type Network = NonNullable<ContainersInfo["networks"]>[number];
type Vm = ContainersInfo["vms"][number];

const loadContainers = () => getInventory("containers");
const useContainers = () => useLive(loadContainers, 30_000);

const DOCKER_STATE: Record<ContainersInfo["docker"], string> = {
  running: "",
  "not running": "Docker is installed but its service is not running.",
  "no access": "Docker runs, but this user may not ask it (not in the docker group).",
  "not installed": "Docker is not installed.",
};

/** "3.77GB" → bytes (Docker's decimal units). */
export function dockerBytes(text: string): number {
  const m = /^([\d.]+)\s*([kMGT]?B)$/.exec(text.trim());
  if (!m) return 0;
  const unit = { B: 1, kB: 1e3, MB: 1e6, GB: 1e9, TB: 1e12 }[m[2]] ?? 1;
  return Number(m[1]) * unit;
}

/** Ports published on every network bypass ufw: Docker writes its own firewall rules. */
const public_ = (c: Container) => c.ports.filter((p) => p.startsWith("0.0.0.0:") || p.startsWith(":::"));

const statusVariant = (c: Container) => (c.state === "running" ? (c.status.includes("unhealthy") ? "warn" : "ok") : c.state === "restarting" ? "crit" : "off");

const CONTAINERS: Column<Container>[] = [
  { key: "name", label: "Name", text: (c) => c.name },
  { key: "image", label: "Image", text: (c) => c.image, render: (c) => <code>{c.image}</code> },
  { key: "status", label: "Status", text: (c) => c.status, render: (c) => <StatusBadge variant={statusVariant(c)} label={c.status} /> },
  { key: "ports", label: "Ports", text: (c) => c.ports.join(" "), render: (c) => (c.ports.length ? <span className="cell-two">{c.ports.filter((p) => !p.startsWith(":::")).map((p) => <code key={p}>{p.replace("->", "→")}</code>)}{public_(c).length > 0 && <StatusBadge variant="warn" label="Every network" />}</span> : "-") },
  { key: "cpu", label: "CPU", text: (c) => c.cpu ?? "-", numeric: true },
  { key: "memory", label: "Memory", text: (c) => c.memory ?? "-", numeric: true },
  { key: "net", label: "Network in / out", text: (c) => c.net_io ?? "-", numeric: true, expert: true },
  { key: "block", label: "Disk read / written", text: (c) => c.block_io ?? "-", numeric: true, expert: true },
];

const STARTS: Record<NonNullable<ContainersInfo["engine"]>["starts"], string> = {
  at_boot: "starts at boot",
  on_use: "starts when a program uses it",
  off: "does not start by itself",
};

/**
 * The Docker bar: Docker's service (running or not, when it starts by itself) and every button
 * that acts on Docker as a whole. One place for them, in a row that wraps on narrow windows.
 */
export function DockerBar({ info }: { info: ContainersInfo }) {
  const openFix = useFix();
  const engine = info.engine;
  const up = info.docker === "running";
  const stopped = info.containers.filter((c) => ["exited", "created", "dead"].includes(c.state));
  if (!engine && !up) return null;
  const running = engine ? engine.running : up;
  const [bootLabel, bootAction] =
    engine?.starts !== "off"
      ? [running ? "Turn off…" : "Do not start by itself…", "containers.stop_docker"]
      : [running ? "Start at boot…" : "Turn on…", "containers.start_docker"];
  return (
    <Panel
      title="Docker"
      subtitle={engine ? `${running ? "Running" : "Not running"} · ${STARTS[engine.starts]}` : "Running"}
      info="Stop Docker when you do not use containers, to save memory and battery. Starting or stopping it asks for your password, because it is a system service. Clean up removes what Docker keeps that nothing uses; you choose each part first."
      source={engine ? "systemctl show docker.service" : undefined}
      span={12}
    >
      <div className="ct-bar">
        {engine && (
          <span className="btn-row">
            <Button small onClick={() => openFix(running ? "containers.stop_docker" : "containers.start_docker", "now")}>
              {running ? "Stop Docker…" : "Start Docker…"}
            </Button>
            <Button small onClick={() => openFix(bootAction, "boot")}>
              {bootLabel}
            </Button>
          </span>
        )}
        {up && (
          <span className="btn-row">
            {stopped.length > 0 && <Button small onClick={() => openFix("containers.remove_stopped")}>Remove stopped ({stopped.length})…</Button>}
            <Button small onClick={() => openFix("containers.clean_up")}>Clean up Docker…</Button>
          </span>
        )}
      </div>
      {!up && <p className="muted ct-bar-note">Docker is not running, so DeeCure cannot list its containers. Start it to see them.</p>}
    </Panel>
  );
}

/** Local time of a log line; the date too when it is not today. */
const logTime = (at: number) => {
  if (!at) return "";
  const d = new Date(at);
  return new Date().toDateString() === d.toDateString() ? d.toLocaleTimeString(undefined, { hour12: false }) : d.toLocaleString(undefined, { hour12: false });
};

/** The newest log lines of one container, read again every 5 seconds. */
function ContainerLogLines({ id }: { id: string }) {
  const { data, error } = useLive(() => getContainerLogs(id), 5_000, id);
  const box = useRef<HTMLPreElement>(null);
  const count = data?.lines.length ?? 0;
  // Show the newest lines first: scroll to the end when new lines arrive.
  useEffect(() => {
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [count]);
  if (!data) return error ? <p className="muted">{error.message}</p> : <p className="muted">Reading the logs…</p>;
  if (!data.lines.length) return <p className="muted">This container has not written any log lines.</p>;
  return (
    <pre className="log ct-logs" ref={box}>
      {data.lines.map((l, i) => (
        <span key={i} className={l.error ? "ct-log-err" : undefined}>
          {l.at ? <span className="muted">{logTime(l.at)} </span> : null}
          {l.text}
          {"\n"}
        </span>
      ))}
    </pre>
  );
}

/** One container: its state, its buttons, and its newest log lines. */
export function ContainerDrawer({ container: c, onClose }: { container: Container; onClose: () => void }) {
  const openFix = useFix();
  const act = (action: string) => {
    onClose();
    openFix(action, c.id);
  };
  const up = c.state === "running" || c.state === "restarting";
  return (
    <Drawer
      title={c.name}
      subtitle={c.image}
      note="Logs update every 5 seconds"
      onClose={onClose}
      actions={
        c.state === "paused" ? undefined : (
          <span className="btn-row">
            {up && <Button small onClick={() => act("containers.restart")}>Restart…</Button>}
            {up ? <Button small onClick={() => act("containers.stop")}>Stop…</Button> : <Button small onClick={() => act("containers.start")}>Start…</Button>}
          </span>
        )
      }
    >
      <KeyValueList
        rows={[
          ["Status", <StatusBadge key="s" variant={statusVariant(c)} label={c.status} />],
          ["Ports", c.ports.length ? c.ports.filter((p) => !p.startsWith(":::")).map((p) => p.replace("->", " → ")).join(", ") : "None"],
          ...(up
            ? ([
                ["CPU", c.cpu ?? "-"],
                ["Memory", c.memory ?? "-"],
              ] as [string, string][])
            : []),
        ]}
      />
      {c.state === "paused" && <p className="muted">This container is paused. Resume it with: docker unpause {c.name}</p>}
      <div className="kn-head">Newest log lines</div>
      <ContainerLogLines id={c.id} />
    </Drawer>
  );
}

/** What a container shows right after DeeCure started, stopped, or restarted it. */
const AFTER: Record<string, Pick<Container, "state" | "status">> = {
  "containers.start": { state: "running", status: "Up · just now" },
  "containers.stop": { state: "exited", status: "Exited · just now" },
  "containers.restart": { state: "running", status: "Restarted · just now" },
};
/** How long such a change is shown without Docker saying the same. */
const AFTER_MS = 20_000;

/**
 * Containers with the changes DeeCure just made shown at once. A Docker reading takes about
 * 2 s (docker stats), so without this a stopped container would still say "Up" for a while.
 * A change is dropped when Docker reports the same state, or after AFTER_MS.
 */
export function useJustChanged(containers: Container[] | undefined): Container[] | undefined {
  const [changed, setChanged] = useState<Record<string, { after: Pick<Container, "state" | "status">; until: number }>>({});
  useEffect(() => {
    const on = (e: Event) => {
      const { action, subject, status } = (e as CustomEvent<FixDone>).detail;
      const after = AFTER[action];
      if (!after || !subject || status !== "succeeded") return;
      setChanged((c) => ({ ...c, [subject]: { after, until: Date.now() + AFTER_MS } }));
    };
    window.addEventListener(FIX_DONE_EVENT, on);
    return () => window.removeEventListener(FIX_DONE_EVENT, on);
  }, []);
  // Each new reading: keep only the changes Docker does not show yet.
  useEffect(() => {
    if (!containers) return;
    setChanged((c) => {
      const kept = Object.fromEntries(Object.entries(c).filter(([id, x]) => x.until > Date.now() && containers.find((k) => k.id === id)?.state !== x.after.state));
      return Object.keys(kept).length === Object.keys(c).length ? c : kept;
    });
  }, [containers]);
  if (!containers) return containers;
  return containers.map((c) => (changed[c.id] ? { ...c, ...changed[c.id].after, cpu: undefined, memory: undefined } : c));
}

export function ContainersList() {
  const { data: loaded, error } = useContainers();
  const containers = useJustChanged(loaded?.containers);
  const info = loaded && containers ? { ...loaded, containers } : loaded;
  const [inspect, setInspect] = useState<string | null>(null);
  if (!info) return <Panel title="Docker containers" span={12}><NoData error={error} waiting="Asking Docker…" /></Panel>;
  if (info.docker !== "running") {
    return (
      <>
        <DockerBar info={info} />
        {!(info.docker === "not running" && info.engine) && <Panel title="Docker containers" span={12}><div className="empty muted">{DOCKER_STATE[info.docker]}</div></Panel>}
      </>
    );
  }
  const running = info.containers.filter((c) => c.state === "running");
  const exposed = running.filter((c) => public_(c).length);
  // Find the container again in each new reading, so the drawer shows its state now.
  const shown = inspect ? info.containers.find((c) => c.id === inspect) : undefined;
  return (
    <>
      <KpiRow
        tiles={[
          { label: "Running", value: String(running.length) },
          { label: "Stopped", value: String(info.containers.length - running.length) },
          { label: "Unhealthy", value: String(running.filter((c) => c.status.includes("unhealthy")).length), status: running.some((c) => c.status.includes("unhealthy")) ? "warn" : "ok" },
          { label: "Images", value: String(info.images.length) },
        ]}
      />
      <DockerBar info={info} />
      <Panel title="Docker containers" subtitle={`${info.containers.length} containers`} info="Click a container to start, stop, or restart it, and to see its logs." source="docker ps -a · docker stats" span={12} flush>
        <DataTable rows={info.containers} columns={CONTAINERS} rowKey={(c) => c.id || c.name} filter={{ column: "status", options: ["Up", "Exited"] }} pageSize={12} onRowClick={(c) => setInspect(c.id)} />
      </Panel>
      {exposed.map((c) => (
        <AlertBanner key={c.name} tone="warn" title={`${c.name} is reachable from every network`} text="Docker publishes ports with its own firewall rules, so ufw does not block them. Bind to 127.0.0.1 to keep it on this computer." />
      ))}
      <NetworksPanel networks={info.networks ?? []} />
      {shown && <ContainerDrawer container={shown} onClose={() => setInspect(null)} />}
    </>
  );
}

/** One image row: an image ID can have several names, and each is a row. */
const imageKey = (i: Image) => `${i.id}|${i.repository}:${i.tag}|${i.created}`;

const IMAGES: Column<Image>[] = [
  { key: "repo", label: "Repository", text: (i) => i.repository, render: (i) => <code>{i.repository}</code> },
  { key: "tag", label: "Tag", text: (i) => i.tag },
  { key: "size", label: "Size", text: (i) => i.size, numeric: true },
  { key: "created", label: "Created", text: (i) => i.created },
  { key: "used", label: "In use", text: (i) => (i.containers ? "Yes" : "No"), render: (i) => (i.containers ? <Icon name="check" size={16} /> : <span className="muted">-</span>) },
];

/** Containers that use an image: by name and tag (`latest` may be left out), or by its short ID. */
const usersOf = (i: Image, containers: Container[]) =>
  containers.filter((c) => c.image === `${i.repository}:${i.tag}` || (i.tag === "latest" && c.image === i.repository) || (i.id !== "" && c.image === i.id.replace("sha256:", "").slice(0, 12)));

/** One image: its sizes, who uses it, and Remove when nothing does. */
export function ImageDrawer({ image: i, containers, onClose }: { image: Image; containers: Container[]; onClose: () => void }) {
  const openFix = useFix();
  const named = i.repository !== "<none>";
  const users = usersOf(i, containers);
  return (
    <Drawer
      title={named ? `${i.repository}:${i.tag}` : "Image without a name"}
      subtitle={i.id.replace("sha256:", "").slice(0, 12)}
      onClose={onClose}
      actions={
        i.containers === 0 && (
          <Button
            small
            onClick={() => {
              onClose();
              openFix("containers.remove_image", i.id);
            }}
          >
            Remove image…
          </Button>
        )
      }
    >
      <KeyValueList
        rows={[
          ["Size", i.size],
          ["Frees when removed", i.unique_size || "-"],
          ["Created", i.created],
          ["Used by", i.containers ? users.map((c) => c.name).join(", ") || `${i.containers} container${i.containers === 1 ? "" : "s"}` : "No container"],
        ]}
      />
      {i.containers > 0 && <p className="muted">A container uses this image, so it cannot be removed. Remove the container first (stopped ones too).</p>}
      {!named && <p className="muted">Images without a name are usually left over from earlier builds.</p>}
    </Drawer>
  );
}

export function ContainersImages() {
  const { mode } = useUi();
  const { data: info, error } = useContainers();
  const openFix = useFix();
  const [inspect, setInspect] = useState<string | null>(null);
  if (!info) return <Panel title="Images" span={12}><NoData error={error} waiting="Asking Docker…" /></Panel>;
  if (info.docker !== "running") return <Panel title="Images" span={12}><div className="empty muted">{DOCKER_STATE[info.docker]}</div></Panel>;
  const shownImage = inspect ? info.images.find((i) => imageKey(i) === inspect) : undefined;
  const used = info.images.filter((i) => i.containers).reduce((s, i) => s + dockerBytes(i.size), 0);
  const unused = info.images.filter((i) => !i.containers).reduce((s, i) => s + dockerBytes(i.size), 0);
  // Images without a name are leftovers of earlier builds; the named ones are what people look for.
  const leftovers = info.images.filter((i) => i.repository === "<none>");
  const named = info.images.filter((i) => i.repository !== "<none>");
  const bytesText = (list: typeof info.images) => bytes(list.reduce((s, i) => s + dockerBytes(i.size), 0));
  return (
    <>
      <Panel title="Image storage" span={4}>
        <Donut segments={[{ name: "In use", value: used, slot: 1, display: `${(used / 1e9).toFixed(1)} GB` }, { name: "Unused", value: unused, tone: "warn", display: `${(unused / 1e9).toFixed(1)} GB` }]} center={{ value: ((used + unused) / 1e9).toFixed(1), subtitle: "GB" }} />
        <p className="muted">Sizes count shared layers in each image, so the total can be more than the space used.</p>
        <div className="ct-cleanup">
          <span className="muted">Remove what Docker keeps that nothing uses: stopped containers, unused images, build cache, networks, and volumes you pick.</span>
          <Button small onClick={() => openFix("containers.clean_up")}>Clean up Docker…</Button>
        </div>
      </Panel>
      <Panel title="Images" subtitle={`${info.images.length} images`} info="Click an image to see who uses it, and to remove one that no container uses." source="docker system df -v" span={8} flush actions={unused > 0 && <Button small onClick={() => openFix("storage.prune_docker_images")}>Prune unused…</Button>}>
        {info.images.length === 0 ? (
          <div className="empty muted">No images.</div>
        ) : (
          <div className="panel-pad">
            <div className="kn-chips">
              <span className="kn-chip">
                named <b>{named.length}</b>
              </span>
              {leftovers.length > 0 && (
                <span className="kn-chip" title="Images without a name, usually left over from earlier builds">
                  unnamed leftovers <b>{leftovers.length}</b> · {bytesText(leftovers)}
                </span>
              )}
              <span className="kn-chip">
                in use <b>{info.images.filter((i) => i.containers).length}</b>
              </span>
            </div>
            <ul className="snap-grid img-grid">
              {named.map((i) => (
                <li
                  key={`${i.repository}:${i.tag}`}
                  className={i.containers ? "" : "img-unused"}
                  title={`${i.repository}:${i.tag}`}
                  role="button"
                  tabIndex={0}
                  onClick={() => setInspect(imageKey(i))}
                  onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), setInspect(imageKey(i)))}
                >
                  <b className="img-name">{i.repository}</b>
                  <span className="muted">
                    :{i.tag} · {i.size}
                  </span>
                  <span className="snap-meta">{i.containers ? <StatusBadge variant="ok" label={`used by ${i.containers}`} /> : <span className="muted">not in use · {i.created}</span>}</span>
                </li>
              ))}
            </ul>
            <ShowAll label={`Show all ${info.images.length} images`}>
              <DataTable rows={info.images} columns={IMAGES} rowKey={imageKey} onRowClick={(i) => setInspect(imageKey(i))} />
            </ShowAll>
          </div>
        )}
      </Panel>
      {atLeast(mode, "expert") && info.build_cache && (
        <Panel
          title="Build cache"
          subtitle={`${info.build_cache.length} entries · ${info.build_cache.filter((c) => c.in_use).length} in use`}
          info="Layers Docker keeps from builds to make the next build faster. Entries not in use can be removed; they are rebuilt when needed."
          source="docker system df -v"
          span={12}
          actions={info.build_cache.some((c) => !c.in_use) && <Button small onClick={() => openFix("storage.prune_docker_build_cache")}>Remove unused…</Button>}
        >
          <KeyValueList
            rows={[
              ["Size of all entries", `${(info.build_cache.reduce((n, c) => n + dockerBytes(c.size), 0) / 1e9).toFixed(2)} GB`],
              ["Not in use (can be removed)", `${(info.build_cache.filter((c) => !c.in_use).reduce((n, c) => n + dockerBytes(c.size), 0) / 1e9).toFixed(2)} GB`],
            ]}
          />
        </Panel>
      )}
      {shownImage && <ImageDrawer image={shownImage} containers={info.containers} onClose={() => setInspect(null)} />}
    </>
  );
}

const VOLUMES: Column<Volume>[] = [
  { key: "name", label: "Name", text: (v) => v.name, render: (v) => <code>{v.name.length > 30 ? `${v.name.slice(0, 12)}…` : v.name}</code> },
  { key: "size", label: "Size", text: (v) => v.size, numeric: true },
  { key: "links", label: "Used by", text: (v) => String(v.links), render: (v) => (v.links ? `${v.links} container${v.links === 1 ? "" : "s"}` : <StatusBadge variant="off" label="Unused" />) },
];

/** One volume: its size, who uses it, and Remove when nothing does. */
export function VolumeDrawer({ volume: v, containers, onClose }: { volume: Volume; containers: Container[]; onClose: () => void }) {
  const openFix = useFix();
  const users = containers.filter((c) => c.volumes?.includes(v.name));
  const used = v.links > 0 || users.length > 0;
  return (
    <Drawer
      title={v.name.length > 40 ? `${v.name.slice(0, 12)}…` : v.name}
      subtitle="Docker volume"
      onClose={onClose}
      actions={
        !used && (
          <Button
            small
            onClick={() => {
              onClose();
              openFix("containers.remove_volume", v.name);
            }}
          >
            Remove volume…
          </Button>
        )
      }
    >
      <KeyValueList
        rows={[
          ["Name", <code key="n" className="wrap-anywhere">{v.name}</code>],
          ["Size", v.size],
          ["Used by", used ? users.map((c) => c.name).join(", ") || `${v.links} container${v.links === 1 ? "" : "s"}` : "No container"],
        ]}
      />
      {used ? (
        <p className="muted">A container uses this volume, so it cannot be removed. Remove the container first (stopped ones too).</p>
      ) : (
        <AlertBanner tone="warn" title="Removing it deletes its data for good" text="A volume can hold a database, uploads, or other files. There is no undo." />
      )}
    </Drawer>
  );
}

export function ContainersVolumes() {
  const { data: info, error } = useContainers();
  const [inspect, setInspect] = useState<string | null>(null);
  if (!info) return <Panel title="Volumes" span={12}><NoData error={error} waiting="Asking Docker…" /></Panel>;
  if (info.docker !== "running") return <Panel title="Volumes" span={12}><div className="empty muted">{DOCKER_STATE[info.docker]}</div></Panel>;
  const shownVolume = inspect ? info.volumes.find((v) => v.name === inspect) : undefined;
  return (
    <>
      <Panel title="Volumes" subtitle={`${info.volumes.length} volumes`} info="Click a volume to see who uses it, and to remove one that no container uses." source="docker system df -v" span={12}>
        {info.volumes.length === 0 ? (
          <div className="empty muted">No volumes.</div>
        ) : (
          <>
            <div className="kn-chips">
              <span className="kn-chip">
                in use <b>{info.volumes.filter((v) => v.links).length}</b>
              </span>
              <span className="kn-chip">
                unused <b>{info.volumes.filter((v) => !v.links).length}</b> · {bytes(info.volumes.filter((v) => !v.links).reduce((s, v) => s + dockerBytes(v.size), 0))}
              </span>
            </div>
            <div className="kn-head svc-head">Largest</div>
            <BarList
              rows={[...info.volumes]
                .sort((a, b) => dockerBytes(b.size) - dockerBytes(a.size))
                .slice(0, 8)
                .map((v) => ({ id: v.name, label: v.name, hint: v.links ? `used by ${v.links} container${v.links === 1 ? "" : "s"}` : "unused", value: dockerBytes(v.size), display: v.size, mono: true, onClick: () => setInspect(v.name) }))}
            />
            <ShowAll label={`Show all ${info.volumes.length} volumes`}>
              <DataTable rows={info.volumes} columns={VOLUMES} rowKey={(v) => v.name} pageSize={14} onRowClick={(v) => setInspect(v.name)} />
            </ShowAll>
          </>
        )}
      </Panel>
      <AlertBanner tone="info" title="Volumes hold data" text="Unused volumes may still hold databases or files you need. Click a volume to see who uses it; removing one deletes its data for good." />
      {shownVolume && <VolumeDrawer volume={shownVolume} containers={info.containers} onClose={() => setInspect(null)} />}
    </>
  );
}

const NETWORKS: Column<Network>[] = [
  { key: "name", label: "Name", text: (n) => n.name, render: (n) => <code>{n.name}</code> },
  { key: "driver", label: "Driver", text: (n) => n.driver },
  { key: "used", label: "Used by", text: (n) => n.containers.join(", "), render: (n) => (n.containers.length ? n.containers.join(", ") : <StatusBadge variant="off" label="Unused" />), wrap: true },
  { key: "kind", label: "Made by", text: (n) => (n.builtin ? "Docker" : "You or Compose") },
];

/** One network: who uses it, and Remove when it is yours and nothing uses it. */
export function NetworkDrawer({ network: n, onClose }: { network: Network; onClose: () => void }) {
  const openFix = useFix();
  const removable = !n.builtin && n.containers.length === 0;
  return (
    <Drawer
      title={n.name}
      subtitle={`Docker network · ${n.driver}`}
      onClose={onClose}
      actions={
        removable && (
          <Button
            small
            onClick={() => {
              onClose();
              openFix("containers.remove_network", n.id);
            }}
          >
            Remove network…
          </Button>
        )
      }
    >
      <KeyValueList
        rows={[
          ["Driver", n.driver],
          ["Used by", n.containers.length ? n.containers.join(", ") : "No container"],
        ]}
      />
      {n.builtin ? (
        <p className="muted">This is one of Docker's own networks. Docker does not allow removing it.</p>
      ) : n.containers.length ? (
        <p className="muted">A container uses this network, so it cannot be removed. Remove the container first (stopped ones too).</p>
      ) : (
        <p className="muted">No container uses it. A Docker Compose project makes its network again on the next docker compose up.</p>
      )}
    </Drawer>
  );
}

/** Docker networks, with a drawer for each. */
export function NetworksPanel({ networks }: { networks: Network[] }) {
  const [inspect, setInspect] = useState<string | null>(null);
  const shown = inspect ? networks.find((n) => n.id === inspect) : undefined;
  return (
    <Panel title="Docker networks" subtitle={`${networks.length} networks`} info="Click a network to see which containers use it, and to remove one you made that nothing uses." source="docker network ls" span={12} flush>
      <DataTable rows={networks} columns={NETWORKS} rowKey={(n) => n.id || n.name} onRowClick={(n) => setInspect(n.id)} pageSize={8} empty="No networks" />
      {shown && <NetworkDrawer network={shown} onClose={() => setInspect(null)} />}
    </Panel>
  );
}

const VMS: Column<Vm>[] = [
  { key: "name", label: "Name", text: (v) => v.name },
  { key: "engine", label: "Engine", text: (v) => v.engine },
  { key: "state", label: "State", text: (v) => (v.running ? "Running" : "Powered off"), render: (v) => <StatusBadge variant={v.running ? "ok" : "off"} label={v.running ? "Running" : "Powered off"} /> },
];

export function ContainersVms() {
  const { data: info, error } = useContainers();
  if (!info) return <Panel title="Virtual machines" span={12}><NoData error={error} waiting="Loading…" /></Panel>;
  return (
    <Panel title="Virtual machines" source="virsh · VBoxManage" span={12} flush>
      <DataTable rows={info.vms} columns={VMS} rowKey={(v) => `${v.engine}|${v.name}`} empty="No virtual machines (libvirt and VirtualBox were checked)" />
    </Panel>
  );
}
