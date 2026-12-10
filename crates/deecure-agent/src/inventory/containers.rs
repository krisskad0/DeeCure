// SPDX-License-Identifier: Apache-2.0

//! Containers and virtual machines: Docker (asked only when it runs, see [`docker_up`]), and
//! VMs from libvirt and VirtualBox. Only read-only commands are used.

use std::collections::HashMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use deecure_core::fix::DockerStart;

use super::command;
use crate::collect::SystemRoot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Container {
    /// The full ID (64 hex characters): what the container fixes name.
    pub id: String,
    pub name: String,
    pub image: String,
    /// As Docker says it, such as "Up 12 hours (healthy)".
    pub status: String,
    /// `running`, `exited`, `paused`, `restarting`, `created`.
    pub state: String,
    /// Such as "0.0.0.0:5432->5432/tcp".
    pub ports: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    /// Network and disk bytes since it started, as Docker says them, such as "1.2MB / 3.4MB".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_io: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_io: Option<String>,
    /// The networks it joins, by name.
    pub networks: Vec<String>,
    /// The volumes it uses, by name (bind mounts of folders are left out).
    pub volumes: Vec<String>,
}

/// One Docker network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Network {
    /// The full ID (64 hex characters).
    pub id: String,
    pub name: String,
    /// Such as `bridge`.
    pub driver: String,
    /// The containers that join it, running or not.
    pub containers: Vec<String>,
    /// Docker's own `bridge`, `host`, and `none`, which Docker never lets anyone remove.
    pub builtin: bool,
}

/// One build cache entry from `docker system df -v`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CacheEntry {
    pub size: String,
    pub in_use: bool,
    pub last_used: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Image {
    /// Such as `sha256:…`.
    pub id: String,
    pub repository: String,
    pub tag: String,
    /// As Docker says it, such as "432MB".
    pub size: String,
    pub created: String,
    pub containers: u32,
    /// The space only this image uses (layers it shares with others are left out): what
    /// removing it frees.
    pub unique_size: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Volume {
    pub name: String,
    pub size: String,
    /// How many containers use it.
    pub links: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vm {
    pub name: String,
    /// `libvirt (system)`, `libvirt (user)`, or `VirtualBox`.
    pub engine: String,
    pub running: bool,
}

/// Docker's system service (`docker.service`), when it has one. Docker Desktop, rootless
/// Docker, and the snap have none, and DeeCure does not start or stop them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Engine {
    /// `docker.service` is active.
    pub running: bool,
    /// When it starts by itself: at boot (`docker.service` enabled), when a program first
    /// uses it (only `docker.socket` enabled), or never.
    pub starts: DockerStart,
}

/// The `containers` inventory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ContainersInfo {
    /// `running`, `not running`, `no access` (user not in the docker group), or `not installed`.
    pub docker: String,
    /// Docker's system service, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<Engine>,
    pub containers: Vec<Container>,
    pub images: Vec<Image>,
    pub volumes: Vec<Volume>,
    pub networks: Vec<Network>,
    pub build_cache: Vec<CacheEntry>,
    pub vms: Vec<Vm>,
}

fn lines_json(text: &str) -> Vec<Value> {
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_owned()
}

/// "a,b" → ["a", "b"].
fn list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Parses `docker network ls --no-trunc --format '{{json .}}'`; `containers` gives who joins
/// each network.
pub fn parse_networks(ls: &str, containers: &[Container]) -> Vec<Network> {
    let mut out: Vec<Network> = lines_json(ls)
        .iter()
        .map(|v| {
            let name = s(v, "Name");
            Network {
                id: s(v, "ID"),
                driver: s(v, "Driver"),
                containers: containers
                    .iter()
                    .filter(|c| c.networks.contains(&name))
                    .map(|c| c.name.clone())
                    .collect(),
                builtin: ["bridge", "host", "none"].contains(&name.as_str()),
                name,
            }
        })
        .collect();
    out.sort_by(|a, b| a.builtin.cmp(&b.builtin).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Parses `docker ps -a --format '{{json .}}'` and `docker stats --no-stream --format '{{json .}}'`.
pub fn parse_containers(ps: &str, stats: &str) -> Vec<Container> {
    let io: HashMap<String, (String, String)> = lines_json(stats)
        .iter()
        .map(|v| (s(v, "Name"), (s(v, "NetIO"), s(v, "BlockIO"))))
        .collect();
    let usage: HashMap<String, (String, String)> = lines_json(stats)
        .iter()
        .map(|v| {
            (
                s(v, "Name"),
                (
                    s(v, "CPUPerc"),
                    s(v, "MemUsage")
                        .split(" / ")
                        .next()
                        .unwrap_or("")
                        .to_owned(),
                ),
            )
        })
        .collect();
    let mut out: Vec<Container> = lines_json(ps)
        .iter()
        .map(|v| {
            let name = s(v, "Names");
            let u = usage.get(&name);
            Container {
                id: s(v, "ID"),
                image: s(v, "Image"),
                status: s(v, "Status"),
                state: s(v, "State"),
                ports: s(v, "Ports")
                    .split(", ")
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect(),
                cpu: u.map(|u| u.0.clone()).filter(|c| !c.is_empty()),
                memory: u.map(|u| u.1.clone()).filter(|m| !m.is_empty()),
                networks: list(&s(v, "Networks")),
                volumes: list(&s(v, "Mounts"))
                    .into_iter()
                    .filter(|m| deecure_core::fix::is_volume_name(m))
                    .collect(),
                net_io: io.get(&name).map(|x| x.0.clone()).filter(|n| !n.is_empty()),
                block_io: io.get(&name).map(|x| x.1.clone()).filter(|b| !b.is_empty()),
                name,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        (a.state != "running")
            .cmp(&(b.state != "running"))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// The build cache entries of `docker system df -v --format '{{json .}}'`.
pub fn parse_build_cache(text: &str) -> Vec<CacheEntry> {
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return Vec::new();
    };
    v.get("BuildCache")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|c| CacheEntry {
            size: s(c, "Size"),
            in_use: s(c, "InUse") == "true",
            last_used: s(c, "LastUsedSince"),
        })
        .collect()
}

/// Parses `docker system df -v --format '{{json .}}'`.
pub fn parse_df(text: &str) -> (Vec<Image>, Vec<Volume>) {
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return (Vec::new(), Vec::new());
    };
    let images = v
        .get("Images")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|i| Image {
            id: s(i, "ID"),
            unique_size: s(i, "UniqueSize"),
            repository: s(i, "Repository"),
            tag: s(i, "Tag"),
            size: s(i, "Size"),
            created: s(i, "CreatedSince"),
            containers: s(i, "Containers").parse().unwrap_or(0),
        })
        .collect();
    let volumes = v
        .get("Volumes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|x| Volume {
            name: s(x, "Name"),
            size: s(x, "Size"),
            links: s(x, "Links").parse().unwrap_or(0),
        })
        .collect();
    (images, volumes)
}

/// Parses `virsh list --all`: " Id   Name     State".
pub fn parse_virsh(text: &str, engine: &str) -> Vec<Vm> {
    text.lines()
        .skip(2)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let name = (*f.get(1)?).to_owned();
            Some(Vm {
                name,
                engine: engine.to_owned(),
                running: f[2..].join(" ") == "running",
            })
        })
        .collect()
}

/// Parses `VBoxManage list vms`: `"win11-test" {uuid}`.
pub fn parse_vbox(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split('"').nth(1))
        .map(str::to_owned)
        .collect()
}

/// Parses `systemctl show docker.service docker.socket -p Id,LoadState,ActiveState,UnitFileState`
/// (one block per unit). `None` when `docker.service` is not there.
pub fn parse_engine(text: &str) -> Option<Engine> {
    let field = |block: &str, k: &str| {
        block
            .lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
            .unwrap_or("")
            .to_owned()
    };
    let unit = |id: &str| {
        text.split("\n\n")
            .find(|b| field(b, "Id") == id && field(b, "LoadState") == "loaded")
    };
    let enabled = |b: &str| {
        matches!(
            field(b, "UnitFileState").as_str(),
            "enabled" | "enabled-runtime"
        )
    };
    let service = unit("docker.service")?;
    let starts = if enabled(service) {
        DockerStart::AtBoot
    } else if unit("docker.socket").is_some_and(enabled) {
        DockerStart::OnUse
    } else {
        DockerStart::Off
    };
    Some(Engine {
        running: field(service, "ActiveState") == "active",
        starts,
    })
}

/// Docker's system service, read with `systemctl show` (no password, and it never starts
/// Docker). `None` without Docker or without the unit.
pub async fn engine(root: &SystemRoot) -> Option<Engine> {
    if !root.path("/usr/bin/docker").exists() {
        return None;
    }
    let text = command::output(
        "systemctl",
        &[
            "show",
            "docker.service",
            "docker.socket",
            "--property=Id,LoadState,ActiveState,UnitFileState",
        ],
        Duration::from_secs(5),
    )
    .await?;
    parse_engine(&text)
}

/// May DeeCure ask Docker now? Only when its service runs. With `docker.socket` on and the
/// service stopped, the socket file is there but any `docker` command would start Docker,
/// so DeeCure would wake it every few minutes. And after a stop, the file can stay behind
/// with nothing listening. Without a service unit (Docker Desktop, rootless), the socket
/// file decides, as before.
pub async fn docker_up(root: &SystemRoot) -> bool {
    if !root.path("/usr/bin/docker").exists() {
        return false;
    }
    match engine(root).await {
        Some(e) => e.running,
        None => root.path("/var/run/docker.sock").exists(),
    }
}

const LIMIT: Duration = Duration::from_secs(15);

/// How many of the newest log lines `container_logs` shows.
pub const LOG_LINES: usize = 200;
/// The longest log line kept, in characters; longer ones are cut.
const LOG_LINE_CHARS: usize = 2000;

/// One line of a container's log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    /// When Docker got it, in milliseconds since 1970; 0 when the line has no time.
    pub at: i64,
    /// Written to the program's error output (stderr).
    pub error: bool,
    pub text: String,
}

/// What `container_logs` answers: the newest lines, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContainerLogs {
    pub lines: Vec<LogLine>,
}

/// Docker's log time, such as `2026-12-09T10:11:12.123456789Z`, in milliseconds since 1970.
pub fn utc_ms(text: &str) -> Option<i64> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let mut d = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut t = hms.splitn(3, ':').map(|p| p.parse::<i64>().ok());
    let (h, min, sec) = (t.next()??, t.next()??, t.next()??);
    let ms: i64 = format!("{frac:0<3}")[..3].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || h > 23 || min > 59 || sec > 60 {
        return None;
    }
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + h) * 60 + min) * 60_000 + sec * 1000 + ms)
}

/// Parses `docker logs --timestamps` output of one stream.
pub fn parse_log(text: &str, error: bool) -> Vec<LogLine> {
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (at, rest) = match l.split_once(' ') {
                Some((time, rest)) => match utc_ms(time) {
                    Some(at) => (at, rest),
                    None => (0, l),
                },
                None => (utc_ms(l).unwrap_or(0), ""),
            };
            LogLine {
                at,
                error,
                text: rest.chars().take(LOG_LINE_CHARS).collect(),
            }
        })
        .collect()
}

/// The two streams in time order (stdout first at the same time), only the newest
/// [`LOG_LINES`].
pub fn merge_logs(out: &str, err: &str) -> Vec<LogLine> {
    let mut lines = parse_log(out, false);
    lines.extend(parse_log(err, true));
    lines.sort_by_key(|l| l.at);
    let extra = lines.len().saturating_sub(LOG_LINES);
    lines.drain(..extra);
    lines
}

/// One container, read now, for a fix plan. `Err` holds a plain-English reason.
pub async fn find(root: &SystemRoot, id: &str) -> Result<Container, String> {
    if !deecure_core::fix::is_docker_id(id) {
        return Err("not a Docker container ID".into());
    }
    if !docker_up(root).await {
        return Err("Docker is not running".into());
    }
    let filter = format!("id={id}");
    let ps = command::output(
        "docker",
        &[
            "ps",
            "-a",
            "--no-trunc",
            "--filter",
            &filter,
            "--format",
            "{{json .}}",
        ],
        LIMIT,
    )
    .await
    .ok_or("Docker did not answer (is this user in the docker group?)")?;
    parse_containers(&ps, "")
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| "this container is not there any more".into())
}

/// A container's restart policy, such as `always` or `no`; empty when Docker does not say.
pub async fn restart_policy(id: &str) -> String {
    command::output(
        "docker",
        &[
            "inspect",
            "--format",
            "{{.HostConfig.RestartPolicy.Name}}",
            id,
        ],
        LIMIT,
    )
    .await
    .map(|t| t.trim().to_owned())
    .unwrap_or_default()
}

/// Parses `docker ps -a --no-trunc --size --format '{{json .}}'`: each container with the
/// size of its own files (the part of "Size" before "(virtual …)").
pub fn parse_with_size(ps: &str) -> Vec<(Container, u64)> {
    let sizes: HashMap<String, u64> = lines_json(ps)
        .iter()
        .map(|v| (s(v, "ID"), super::storage::docker_size(&s(v, "Size"))))
        .collect();
    parse_containers(ps, "")
        .into_iter()
        .map(|c| {
            let size = sizes.get(&c.id).copied().unwrap_or(0);
            (c, size)
        })
        .collect()
}

/// Containers that are not running and can be removed (exited, created, or dead), with the
/// size of their own files. Empty when Docker does not run or does not answer.
pub async fn stopped(root: &SystemRoot) -> Vec<(Container, u64)> {
    if !docker_up(root).await {
        return Vec::new();
    }
    let ps = command::output(
        "docker",
        &[
            "ps",
            "-a",
            "--no-trunc",
            "--size",
            "--filter",
            "status=exited",
            "--filter",
            "status=created",
            "--filter",
            "status=dead",
            "--format",
            "{{json .}}",
        ],
        Duration::from_secs(60),
    )
    .await
    .unwrap_or_default();
    parse_with_size(&ps)
}

/// Every container (running or not) and every network, read now, for a fix plan.
pub async fn containers_and_networks(
    root: &SystemRoot,
) -> Result<(Vec<Container>, Vec<Network>), String> {
    if !docker_up(root).await {
        return Err("Docker is not running".into());
    }
    let ps = command::output(
        "docker",
        &["ps", "-a", "--no-trunc", "--format", "{{json .}}"],
        LIMIT,
    )
    .await
    .ok_or("Docker did not answer (is this user in the docker group?)")?;
    let containers = parse_containers(&ps, "");
    let ls = command::output(
        "docker",
        &["network", "ls", "--no-trunc", "--format", "{{json .}}"],
        LIMIT,
    )
    .await
    .unwrap_or_default();
    let networks = parse_networks(&ls, &containers);
    Ok((containers, networks))
}

/// Images, volumes, and the build cache with their sizes (`docker system df -v`), read now,
/// for a fix plan.
pub async fn images_and_volumes(
    root: &SystemRoot,
) -> Result<(Vec<Image>, Vec<Volume>, Vec<CacheEntry>), String> {
    if !docker_up(root).await {
        return Err("Docker is not running".into());
    }
    let df = command::output(
        "docker",
        &["system", "df", "-v", "--format", "{{json .}}"],
        Duration::from_secs(60),
    )
    .await
    .ok_or("Docker did not answer (is this user in the docker group?)")?;
    let (images, volumes) = parse_df(&df);
    Ok((images, volumes, parse_build_cache(&df)))
}

/// The names an image has and whether it came from a registry (it has a digest, so
/// `docker pull` can get it again). `None` when Docker does not know the image.
pub async fn image_names(id: &str) -> Option<(Vec<String>, bool)> {
    let text = command::output(
        "docker",
        &[
            "image",
            "inspect",
            "--format",
            "{{json .RepoTags}} {{json .RepoDigests}}",
            id,
        ],
        LIMIT,
    )
    .await?;
    let (tags, digests) = text.trim().split_once(' ')?;
    let tags: Vec<String> = serde_json::from_str(tags).unwrap_or_default();
    let digests: Vec<String> = serde_json::from_str(digests).unwrap_or_default();
    Some((tags, !digests.is_empty()))
}

/// The names of the running containers. Empty when Docker does not run or does not answer.
pub async fn running_names(root: &SystemRoot) -> Vec<String> {
    if !docker_up(root).await {
        return Vec::new();
    }
    command::output("docker", &["ps", "--format", "{{.Names}}"], LIMIT)
        .await
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The newest log lines of one container (`docker logs --timestamps --tail 200`). Only reads.
/// `Err` holds a plain-English reason.
pub async fn container_logs(root: &SystemRoot, id: &str) -> Result<ContainerLogs, String> {
    if !deecure_core::fix::is_docker_id(id) {
        return Err("not a Docker container ID".into());
    }
    if !docker_up(root).await {
        return Err("Docker is not running".into());
    }
    let tail = LOG_LINES.to_string();
    let child = tokio::process::Command::new("docker")
        .args(["logs", "--timestamps", "--tail", &tail, id])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("could not run docker: {e}"))?;
    let out = tokio::time::timeout(LIMIT, child.wait_with_output())
        .await
        .map_err(|_| "docker logs took too long".to_owned())?
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        // Such as a log driver that cannot be read back, or a container that is gone.
        let why = stderr.lines().rev().find(|l| !l.trim().is_empty());
        return Err(why.unwrap_or("docker logs failed").to_owned());
    }
    Ok(ContainerLogs {
        lines: merge_logs(&stdout, &stderr),
    })
}

pub async fn read(root: &SystemRoot) -> ContainersInfo {
    let mut info = ContainersInfo {
        engine: engine(root).await,
        ..ContainersInfo::default()
    };
    let up = match &info.engine {
        Some(e) => e.running,
        None => root.path("/var/run/docker.sock").exists(),
    };
    info.docker = if !root.path("/usr/bin/docker").exists() {
        "not installed".into()
    } else if !up {
        "not running".into()
    } else {
        match command::output(
            "docker",
            &["ps", "-a", "--no-trunc", "--format", "{{json .}}"],
            LIMIT,
        )
        .await
        {
            None => "no access".into(),
            Some(ps) => {
                // At the same time: `docker stats` alone takes about 2 s (it measures CPU
                // over a short time), and the others then cost nothing extra.
                let (stats, df, networks) = tokio::join!(
                    command::output(
                        "docker",
                        &["stats", "--no-stream", "--format", "{{json .}}"],
                        LIMIT,
                    ),
                    command::output(
                        "docker",
                        &["system", "df", "-v", "--format", "{{json .}}"],
                        LIMIT,
                    ),
                    command::output(
                        "docker",
                        &["network", "ls", "--no-trunc", "--format", "{{json .}}"],
                        LIMIT,
                    ),
                );
                let (stats, df, networks) = (
                    stats.unwrap_or_default(),
                    df.unwrap_or_default(),
                    networks.unwrap_or_default(),
                );
                info.containers = parse_containers(&ps, &stats);
                (info.images, info.volumes) = parse_df(&df);
                info.networks = parse_networks(&networks, &info.containers);
                info.build_cache = parse_build_cache(&df);
                "running".into()
            }
        }
    };
    if root.path("/usr/bin/virsh").exists() {
        for (uri, engine) in [
            ("qemu:///system", "libvirt (system)"),
            ("qemu:///session", "libvirt (user)"),
        ] {
            if let Some(text) = command::output("virsh", &["-c", uri, "list", "--all"], LIMIT).await
            {
                info.vms.extend(parse_virsh(&text, engine));
            }
        }
    }
    if root.path("/usr/bin/VBoxManage").exists() {
        let all = parse_vbox(
            &command::output("VBoxManage", &["list", "vms"], LIMIT)
                .await
                .unwrap_or_default(),
        );
        let running = parse_vbox(
            &command::output("VBoxManage", &["list", "runningvms"], LIMIT)
                .await
                .unwrap_or_default(),
        );
        info.vms.extend(all.into_iter().map(|name| Vm {
            running: running.contains(&name),
            name,
            engine: "VirtualBox".into(),
        }));
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docker_and_vms() {
        let ps = r#"{"Names":"redis-dev","Image":"redis:7","Status":"Up 12 hours","State":"running","Ports":"127.0.0.1:6379->6379/tcp"}
{"Names":"old","Image":"x","Status":"Exited (0) 2 days ago","State":"exited","Ports":""}
{"Names":"pg-dev","Image":"postgres:16","Status":"Up 12 hours","State":"running","Ports":"0.0.0.0:5432->5432/tcp, :::5432->5432/tcp"}"#;
        let stats = r#"{"Name":"pg-dev","CPUPerc":"0.20%","MemUsage":"142MiB / 7.6GiB","NetIO":"1.2MB / 3.4MB","BlockIO":"10MB / 0B"}"#;
        let c = parse_containers(ps, stats);
        assert_eq!(
            c.iter()
                .find(|x| x.name == "pg-dev")
                .and_then(|x| x.net_io.as_deref()),
            Some("1.2MB / 3.4MB")
        );
        let cache = parse_build_cache(
            r#"{"Images":[],"BuildCache":[{"Size":"12MB","InUse":"false","LastUsedSince":"28 hours ago"},{"Size":"0B","InUse":"true","LastUsedSince":"now"}]}"#,
        );
        assert_eq!(cache.len(), 2);
        assert!(!cache[0].in_use && cache[1].in_use);
        assert_eq!(
            c.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
            ["pg-dev", "redis-dev", "old"]
        );
        assert_eq!(
            (c[0].ports.len(), c[0].memory.as_deref()),
            (2, Some("142MiB"))
        );
        let (images, volumes) = parse_df(
            r#"{"Images":[{"Repository":"postgres","Tag":"16","Size":"432MB","CreatedSince":"3 weeks ago","Containers":"1"}],"Volumes":[{"Name":"pgdata","Size":"980MB","Links":"1"}]}"#,
        );
        assert_eq!(
            (images[0].containers, volumes[0].name.as_str()),
            (1, "pgdata")
        );
        let vms = parse_virsh(
            " Id   Name        State\n-----------------------------\n 1    ubuntu-vm   running\n -    win11       shut off\n",
            "libvirt (system)",
        );
        assert_eq!(
            vms.iter()
                .map(|v| (v.name.as_str(), v.running))
                .collect::<Vec<_>>(),
            [("ubuntu-vm", true), ("win11", false)]
        );
        assert_eq!(parse_vbox("\"win11-test\" {1234}\n"), ["win11-test"]);
    }

    #[test]
    fn reads_networks_and_who_joins_them() {
        let ps = r#"{"ID":"1","Names":"api","Image":"x","Status":"Up","State":"running","Ports":"","Networks":"app_default,bridge","Mounts":"pgdata,/home/me/src"}
{"ID":"2","Names":"old","Image":"x","Status":"Exited (0)","State":"exited","Ports":"","Networks":"app_default","Mounts":""}"#;
        let c = parse_containers(ps, "");
        assert_eq!(c[0].volumes, ["pgdata"], "a folder is not a volume");
        let ls = r#"{"ID":"n1","Name":"bridge","Driver":"bridge"}
{"ID":"n2","Name":"app_default","Driver":"bridge"}
{"ID":"n3","Name":"spare","Driver":"bridge"}"#;
        let n = parse_networks(ls, &c);
        assert_eq!(
            n.iter()
                .map(|x| (x.name.as_str(), x.containers.len(), x.builtin))
                .collect::<Vec<_>>(),
            [
                ("app_default", 2, false),
                ("spare", 0, false),
                ("bridge", 1, true)
            ]
        );
    }

    #[test]
    fn reads_the_size_of_each_containers_own_files() {
        let id = "c".repeat(64);
        let ps = format!(
            r#"{{"ID":"{id}","Names":"old","Image":"x","Status":"Exited (0) 2 days ago","State":"exited","Ports":"","Size":"12.5MB (virtual 300MB)"}}"#
        );
        let list = parse_with_size(&ps);
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].0.id.as_str(), list[0].1),
            (id.as_str(), 12_500_000)
        );
    }

    #[test]
    fn reads_the_docker_service_and_when_it_starts() {
        let show = |service: &str, socket: &str| {
            format!(
                "Id=docker.service\nLoadState=loaded\n{service}\n\nId=docker.socket\nLoadState=loaded\n{socket}\n"
            )
        };
        let engine = |running, starts| Some(Engine { running, starts });
        assert_eq!(
            parse_engine(&show(
                "ActiveState=inactive\nUnitFileState=enabled",
                "ActiveState=inactive\nUnitFileState=enabled"
            )),
            engine(false, DockerStart::AtBoot)
        );
        // Measured on a real laptop: the service off at boot, the socket on.
        assert_eq!(
            parse_engine(&show(
                "ActiveState=active\nUnitFileState=disabled",
                "ActiveState=active\nUnitFileState=enabled"
            )),
            engine(true, DockerStart::OnUse)
        );
        assert_eq!(
            parse_engine(&show(
                "ActiveState=inactive\nUnitFileState=disabled",
                "ActiveState=inactive\nUnitFileState=disabled"
            )),
            engine(false, DockerStart::Off)
        );
        assert_eq!(
            parse_engine(
                "Id=docker.service\nLoadState=not-found\nActiveState=inactive\nUnitFileState=\n"
            ),
            None
        );
    }

    #[test]
    fn reads_log_times_and_merges_both_streams() {
        assert_eq!(utc_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            utc_ms("2026-12-09T10:11:12.123456789Z"),
            Some(1_796_811_072_123)
        );
        assert_eq!(utc_ms("2024-02-29T00:00:00.5Z"), Some(1_709_164_800_500));
        assert_eq!(utc_ms("not a time"), None);
        assert_eq!(utc_ms("2026-13-01T00:00:00Z"), None);
        let out = "2026-12-09T10:00:01.000000000Z ready\n2026-12-09T10:00:03.000000000Z GET /\n";
        let err = "2026-12-09T10:00:02.000000000Z warning: low memory\nno time here\n";
        let lines = merge_logs(out, err);
        assert_eq!(
            lines
                .iter()
                .map(|l| (l.text.as_str(), l.error))
                .collect::<Vec<_>>(),
            [
                ("no time here", true),
                ("ready", false),
                ("warning: low memory", true),
                ("GET /", false)
            ]
        );
        let many: String = (0..LOG_LINES + 50)
            .map(|i| format!("2026-12-09T10:00:00.{i:09}Z line {i}\n"))
            .collect();
        let kept = merge_logs(&many, "");
        assert_eq!(kept.len(), LOG_LINES);
        assert_eq!(
            kept.last().unwrap().text,
            format!("line {}", LOG_LINES + 49)
        );
    }

    #[tokio::test]
    async fn logs_need_a_full_container_id() {
        let root = SystemRoot::at(std::env::temp_dir());
        for id in ["", "pg", "--follow", &"A".repeat(64)] {
            assert!(container_logs(&root, id).await.is_err(), "{id}");
        }
    }
}
