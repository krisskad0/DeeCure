// SPDX-License-Identifier: Apache-2.0

//! The fix planner: turns live data into a [`Plan`] the person reviews before anything
//! runs. Planning only reads. The desktop app or CLI runs the steps (inside the person's
//! session, so polkit can ask for the password) and sends the result back to be recorded.

use std::time::Duration;

use deecure_core::fix::{Call, DockerStart, Plan, Step, Undo};
use deecure_core::{FixActionId, RuleId, SnapshotKind};

use crate::collect::UpdatesInfo;
use crate::context::Agent;
use crate::inventory::{command, containers, kernel, packages, storage, units};
use crate::store;

pub use deecure_core::fix::ACTIONS;

mod repairs;

#[allow(clippy::too_many_arguments)] // one argument per field, in the order a step reads
fn step(
    id: &str,
    title: &str,
    description: String,
    size: Option<u64>,
    undo: Undo,
    checked: bool,
    command: String,
    call: Call,
) -> Step {
    Step {
        id: id.into(),
        title: title.into(),
        description,
        size,
        undo,
        checked,
        command,
        call,
    }
}

/// `on` or `off`.
fn on_off(state: &str) -> Result<bool, String> {
    match state {
        "on" => Ok(true),
        "off" => Ok(false),
        other => Err(format!("'{other}' is not on or off")),
    }
}

fn need<'a>(subject: Option<&'a str>, what: &str) -> Result<&'a str, String> {
    subject
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("this fix needs a {what}"))
}

/// A GNOME idle time in seconds, in words: "never", "5 minutes".
fn idle_text(seconds: Option<&str>) -> String {
    match seconds.and_then(|s| s.parse::<u32>().ok()) {
        Some(0) => "never".into(),
        Some(s) => deecure_core::fix::idle_words(s),
        None => "not reported".into(),
    }
}

/// What screen lock does when the screen turns off, after a space, or nothing when it is off.
/// GNOME locks `lock-delay` seconds after the screen turns off, not always at the same time.
fn lock_words(on: bool, delay: Option<u32>) -> String {
    match (on, delay) {
        (false, _) => String::new(),
        (true, Some(0)) => {
            " Your screen lock is on, so the screen also locks when it turns off.".into()
        }
        (true, Some(d)) => format!(
            " Your screen lock is on: the screen locks {} after it turns off.",
            deecure_core::fix::idle_words(d)
        ),
        (true, None) => {
            " Your screen lock is on, so the screen locks when it turns off, or soon after.".into()
        }
    }
}

async fn disabled_snaps(agent: &Agent) -> Vec<(String, String, u64)> {
    let list = command::output("snap", &["list", "--all"], Duration::from_secs(10))
        .await
        .unwrap_or_default();
    storage::disabled_snaps(&list)
        .into_iter()
        .map(|(n, r)| {
            let size = std::fs::metadata(
                agent
                    .root
                    .path(&format!("/var/lib/snapd/snaps/{n}_{r}.snap")),
            )
            .map(|m| m.len())
            .unwrap_or(0);
            (n, r, size)
        })
        .collect()
}

/// Steps that clean one storage candidate.
async fn storage_steps(agent: &Agent, candidate: &storage::Candidate) -> Vec<Step> {
    let c = candidate;
    let one = |id: &str, undo: Undo, command: &str, call: Call| {
        vec![step(
            id,
            &c.title,
            c.details.clone(),
            Some(c.size),
            undo,
            true,
            command.into(),
            call,
        )]
    };
    match c.action.as_str() {
        "storage.empty_trash" => one("trash", Undo::None, "gio trash --empty", Call::EmptyTrash),
        "storage.clear_thumbnails" => one(
            "thumbnails",
            Undo::Regenerates,
            "rm -r ~/.cache/thumbnails/*",
            Call::ClearThumbnails,
        ),
        "storage.clean_apt_cache" => one(
            "apt",
            Undo::Regenerates,
            "sudo apt-get clean",
            Call::CleanAptCache,
        ),
        "storage.vacuum_journal" => one(
            "journal",
            Undo::None,
            "sudo journalctl --vacuum-size=200M",
            Call::VacuumJournal { keep_mb: 200 },
        ),
        "storage.prune_docker_images" => one(
            "docker",
            Undo::Regenerates,
            "docker image prune --all --force",
            Call::DockerPruneImages,
        ),
        "storage.prune_docker_build_cache" => one(
            "docker-build",
            Undo::Regenerates,
            "docker builder prune --force",
            Call::DockerPruneBuildCache,
        ),
        "storage.remove_old_snap_revisions" => disabled_snaps(agent)
            .await
            .into_iter()
            .map(|(name, rev, size)| {
                step(
                    &format!("snap-{name}-{rev}"),
                    &format!("Remove {name} revision {rev}"),
                    "Kept after an update; not used".into(),
                    Some(size),
                    Undo::None,
                    true,
                    format!("sudo snap remove {name} --revision={rev}"),
                    Call::RemoveSnapRevision {
                        name,
                        revision: rev,
                    },
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A stopped container that saved this much inside itself is not ticked for removal.
const KEEP_CONTAINER_BYTES: u64 = 1_000_000;

/// Bytes in Docker's decimal units: "512 B", "12 kB", "3.4 MB", "1.2 GB".
fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} kB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

/// "1 container", "3 containers".
fn count_words(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// "postgres:16", or the short ID for an image without a name.
fn image_label(i: &containers::Image) -> String {
    if i.repository == "<none>" {
        short_image(&i.id).to_owned()
    } else {
        format!("{}:{}", i.repository, i.tag)
    }
}

/// `sha256:0123456789ab…` → `0123456789ab`.
fn short_image(id: &str) -> &str {
    let hex = id.strip_prefix("sha256:").unwrap_or(id);
    hex.get(..12).unwrap_or(hex)
}

/// One step per stopped container. Files a container saved inside itself (not in a volume)
/// go with it, so one holding more than a little is left for the person to tick.
fn stopped_steps(list: Vec<(containers::Container, u64)>) -> Vec<Step> {
    list.into_iter()
        .map(|(c, size)| {
            let keep = size >= KEEP_CONTAINER_BYTES;
            let mut description = format!("{} · {}", c.image, c.status);
            if size > 0 {
                description.push_str(&format!(
                    " · {} of files saved inside it are removed with it",
                    size_text(size)
                ));
            }
            if keep {
                description.push_str(". Not ticked: check that you do not need them");
            }
            description.push_str(". Its volumes stay.");
            step(
                &format!("rm-{}", c.id.get(..12).unwrap_or(&c.id)),
                &format!("Remove {}", c.name),
                description,
                Some(size),
                Undo::None,
                !keep,
                format!("docker rm {}", c.name),
                Call::RemoveContainer {
                    id: c.id,
                    name: c.name,
                },
            )
        })
        .collect()
}

/// Removing one volume: its data is gone for good.
fn volume_step(name: &str, size: u64, checked: bool) -> Step {
    step(
        &format!("volume-{name}"),
        &format!("Remove volume {name}"),
        "No container uses it. Everything saved in it is deleted for good: databases, uploads, and other files. There is no undo.".into(),
        Some(size),
        Undo::None,
        checked,
        format!("docker volume rm {name}"),
        Call::RemoveVolume {
            name: name.to_owned(),
        },
    )
}

/// Builds the plan for one fix. `subject` names the target for fixes that need one: a
/// service unit, a startup app ID, `pid:name` for a process, or a power profile.
pub async fn plan(agent: &Agent, action: &str, subject: Option<&str>) -> Result<Plan, String> {
    let id = FixActionId::new(action).map_err(|e| e.to_string())?;
    let title = ACTIONS
        .iter()
        .find(|(a, _, _)| *a == action)
        .map(|(_, t, _)| (*t).to_owned())
        .ok_or_else(|| format!("unknown fix '{action}'"))?;
    let mut rule = None;
    let mut subtitle = String::new();
    let steps: Vec<Step> = match action {
        "storage.free_space" => {
            rule = RuleId::new("storage.root_almost_full").ok();
            subtitle = "Main disk ( / )".into();
            let info = storage::read(&agent.root).await;
            let mut steps = Vec::new();
            for c in &info.candidates {
                steps.extend(storage_steps(agent, c).await);
            }
            steps
        }
        // Cleanup parts; the other storage fixes (log cap, snap versions, scheduler) are below.
        a if a.starts_with("storage.")
            && !matches!(
                a,
                "storage.cap_journal"
                    | "storage.keep_fewer_snaps"
                    | "storage.set_disk_scheduler"
                    | "storage.fstab_nofail"
            ) =>
        {
            let info = storage::read(&agent.root).await;
            match info.candidates.iter().find(|c| c.action == a) {
                Some(c) => storage_steps(agent, c).await,
                None => Vec::new(),
            }
        }
        "packages.autoremove" | "packages.purge_residual_config" => {
            let info = packages::read(&agent.root).await;
            let found = info.removable.into_iter().find(|r| r.action == action);
            match (action, found) {
                ("packages.autoremove", Some(r)) => vec![step(
                    "autoremove",
                    &r.title,
                    r.names.join(", "),
                    Some(r.size),
                    Undo::Regenerates,
                    true,
                    "sudo apt-get autoremove".into(),
                    Call::Autoremove,
                )],
                ("packages.purge_residual_config", Some(r)) => vec![step(
                    "purge",
                    &r.title,
                    r.names.join(", "),
                    None,
                    Undo::None,
                    true,
                    format!("sudo apt-get purge {}", r.names.join(" ")),
                    Call::PurgeResidual { packages: r.names },
                )],
                _ => Vec::new(),
            }
        }
        "security.install_security_updates" | "system.install_updates" => {
            let security_only = action == "security.install_security_updates";
            if security_only {
                rule = RuleId::new("security.updates_pending").ok();
            }
            let snapshot = store::lock(&agent.store)
                .latest_snapshot(SnapshotKind::Updates)
                .map_err(|e| e.to_string())?;
            let info: UpdatesInfo = snapshot
                .and_then(|s| serde_json::from_value(s.data).ok())
                .unwrap_or_default();
            // A package name as subject installs only that update (such as linux-firmware).
            let names: Vec<String> = info
                .pending
                .iter()
                .filter(|p| p.security || !security_only)
                // Phased updates wait until Ubuntu rolls them out to this computer.
                .filter(|p| !p.phased)
                .filter(|p| subject.is_none_or(|s| s == p.name))
                .map(|p| p.name.clone())
                .collect();
            subtitle = if security_only {
                "Security archive".into()
            } else {
                "All pending updates".into()
            };
            if names.is_empty() {
                Vec::new()
            } else {
                let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
                    + if names.len() > 4 { " and more" } else { "" };
                vec![step(
                    "updates",
                    &format!(
                        "Install {} update{}",
                        names.len(),
                        if names.len() == 1 { "" } else { "s" }
                    ),
                    shown,
                    None,
                    Undo::None,
                    true,
                    format!("sudo apt-get install --only-upgrade {}", names.join(" ")),
                    Call::UpgradePackages { packages: names },
                )]
            }
        }
        "security.enable_firewall" => {
            rule = RuleId::new("security.firewall_off").ok();
            subtitle = "ufw · incoming connections blocked, outgoing allowed".into();
            vec![step("ufw", "Turn on the ufw firewall", "Your own apps keep working; other computers can no longer reach programs listening on this one".into(), None, Undo::Full, true, "sudo ufw enable".into(), Call::SetFirewall { on: true })]
        }
        "system.remove_old_kernels" => {
            let k = kernel::read(&agent.root);
            subtitle = "The running and newest kernels are kept".into();
            let old: Vec<&kernel::InstalledKernel> =
                k.installed.iter().filter(|i| i.status == "old").collect();
            if old.is_empty() {
                Vec::new()
            } else {
                vec![step(
                    "kernels",
                    &format!(
                        "Remove {} old kernel{}",
                        old.len(),
                        if old.len() == 1 { "" } else { "s" }
                    ),
                    old.iter()
                        .map(|i| i.version.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    Some(old.iter().map(|i| i.size).sum()),
                    Undo::None,
                    true,
                    format!("sudo apt-get purge linux-image-{}", old[0].version),
                    Call::RemoveKernels {
                        versions: old.iter().map(|i| i.version.clone()).collect(),
                    },
                )]
            }
        }
        "services.restart" | "services.disable" | "services.enable" => {
            let unit = need(subject, "service")?.to_owned();
            if action == "services.restart" {
                rule = RuleId::new("services.unit_failed").ok();
            }
            subtitle = unit.clone();
            let (title, cmd, call, undo) = match action {
                "services.restart" => (
                    "Restart the service",
                    format!("sudo systemctl restart {unit}"),
                    Call::RestartService { unit: unit.clone() },
                    Undo::None,
                ),
                "services.disable" => (
                    "Stop it and do not start it at boot",
                    format!("sudo systemctl disable --now {unit}"),
                    Call::SetServiceEnabled {
                        unit: unit.clone(),
                        enabled: false,
                    },
                    Undo::Full,
                ),
                _ => (
                    "Start it now and at every boot",
                    format!("sudo systemctl enable --now {unit}"),
                    Call::SetServiceEnabled {
                        unit: unit.clone(),
                        enabled: true,
                    },
                    Undo::Full,
                ),
            };
            vec![step(
                "service",
                title,
                unit.clone(),
                None,
                undo,
                true,
                cmd,
                call,
            )]
        }
        "services.disable_startup_app" | "services.enable_startup_app" => {
            let id = need(subject, "startup app")?;
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
            let app = units::startup(&agent.root, home.as_deref())
                .into_iter()
                .find(|a| a.id == id)
                .ok_or_else(|| format!("no startup app '{id}'"))?;
            let enabled = action.ends_with("enable_startup_app");
            subtitle = app.name.clone();
            vec![step(
                "autostart",
                if enabled {
                    "Start it at login"
                } else {
                    "Do not start it at login"
                },
                app.command.clone(),
                None,
                Undo::Full,
                true,
                format!("~/.config/autostart/{id}: X-GNOME-Autostart-enabled={enabled}"),
                Call::SetStartupApp {
                    id: id.to_owned(),
                    enabled,
                },
            )]
        }
        "processes.end" => {
            let s = need(subject, "process (pid:name)")?;
            let (pid, name) = s
                .split_once(':')
                .ok_or("the process is given as pid:name")?;
            let pid: u32 = pid.parse().map_err(|_| "not a process ID")?;
            subtitle = format!("{name} (PID {pid})");
            vec![step(
                "end",
                "Ask it to quit",
                "Unsaved work in it may be lost".into(),
                None,
                Undo::None,
                true,
                format!("kill {pid}"),
                Call::EndProcess {
                    pid,
                    name: name.to_owned(),
                },
            )]
        }
        "containers.start" | "containers.stop" | "containers.restart" => {
            let id = need(subject, "container")?;
            let c = containers::find(&agent.root, id).await?;
            let name = c.name.clone();
            subtitle = name.clone();
            let up = matches!(c.state.as_str(), "running" | "restarting");
            if c.state == "paused" {
                return Err(format!(
                    "{name} is paused; resume it first with: docker unpause {name}"
                ));
            }
            let (id, call_name) = (c.id.clone(), name.clone());
            match action {
                "containers.start" => {
                    if up {
                        return Err(format!("{name} is already running"));
                    }
                    vec![step(
                        "start",
                        "Start the container",
                        c.image.clone(),
                        None,
                        Undo::Full,
                        true,
                        format!("docker start {name}"),
                        Call::StartContainer {
                            id,
                            name: call_name,
                        },
                    )]
                }
                "containers.stop" => {
                    if !up {
                        return Err(format!("{name} is not running"));
                    }
                    let policy = containers::restart_policy(&c.id).await;
                    let mut description = "Docker asks it to quit, and ends it if it is still running after its stop time (10 seconds unless the container sets another).".to_owned();
                    if policy == "always" {
                        description.push_str(
                            " It is set to restart always, so it starts again when Docker starts, such as at the next boot.",
                        );
                    }
                    vec![step(
                        "stop",
                        "Stop the container",
                        description,
                        None,
                        Undo::Full,
                        true,
                        format!("docker stop {name}"),
                        Call::StopContainer {
                            id,
                            name: call_name,
                        },
                    )]
                }
                _ => vec![step(
                    "restart",
                    "Restart the container",
                    "Docker stops it, then starts it again. Work it holds only in memory is lost."
                        .into(),
                    None,
                    Undo::None,
                    true,
                    format!("docker restart {name}"),
                    Call::RestartContainer {
                        id,
                        name: call_name,
                    },
                )],
            }
        }
        "containers.remove_stopped" => {
            if !containers::docker_up(&agent.root).await {
                return Err("Docker is not running".into());
            }
            let list = containers::stopped(&agent.root).await;
            subtitle = count_words(list.len(), "stopped container");
            stopped_steps(list)
        }
        "containers.remove_image" => {
            let id = need(subject, "image")?;
            if !deecure_core::fix::is_image_id(id) {
                return Err("not a Docker image ID".into());
            }
            let (images, _, _) = containers::images_and_volumes(&agent.root).await?;
            let rows: Vec<_> = images.iter().filter(|i| i.id == id).collect();
            let first = rows.first().ok_or("this image is not there any more")?;
            if first.containers > 0 {
                return Err(format!(
                    "{} is used by {}. Remove those containers first.",
                    image_label(first),
                    count_words(first.containers as usize, "container")
                ));
            }
            let (names, pulled) = containers::image_names(id)
                .await
                .ok_or("this image is not there any more")?;
            let size = storage::docker_size(&first.unique_size);
            subtitle = if names.is_empty() {
                "An image without a name".into()
            } else {
                names.join(", ")
            };
            let (undo, again) = if pulled {
                (
                    Undo::Regenerates,
                    "It came from a registry, so docker pull gets it again.",
                )
            } else {
                (
                    Undo::None,
                    "It was built on this computer: only a new build makes it again.",
                )
            };
            if names.is_empty() {
                vec![step(
                    "rmi",
                    "Remove the image",
                    format!("Not used by any container. {again}"),
                    Some(size),
                    undo,
                    true,
                    format!("docker rmi {}", short_image(id)),
                    Call::RemoveImage {
                        id: id.to_owned(),
                        tag: None,
                    },
                )]
            } else {
                // One step per name: the image goes with its last name, so the space is
                // counted on that step only.
                let last = names.len() - 1;
                names
                    .iter()
                    .enumerate()
                    .map(|(n, name)| {
                        step(
                            &format!("rmi-{n}"),
                            &format!("Remove {name}"),
                            if n == last {
                                format!("Not used by any container. {again}")
                            } else {
                                "Only this name goes: the image keeps its other names.".into()
                            },
                            (n == last).then_some(size),
                            undo,
                            true,
                            format!("docker rmi {name}"),
                            Call::RemoveImage {
                                id: id.to_owned(),
                                tag: Some(name.clone()),
                            },
                        )
                    })
                    .collect()
            }
        }
        "containers.remove_volume" => {
            let name = need(subject, "volume")?;
            if !deecure_core::fix::is_volume_name(name) {
                return Err("not a Docker volume name".into());
            }
            let (all, _) = containers::containers_and_networks(&agent.root).await?;
            let users: Vec<&str> = all
                .iter()
                .filter(|c| c.volumes.iter().any(|v| v == name))
                .map(|c| c.name.as_str())
                .collect();
            if !users.is_empty() {
                return Err(format!(
                    "{name} is used by {}. Remove those containers first.",
                    users.join(", ")
                ));
            }
            let (_, volumes, _) = containers::images_and_volumes(&agent.root).await?;
            let volume = volumes
                .iter()
                .find(|v| v.name == name)
                .ok_or("this volume is not there any more")?;
            subtitle = name.to_owned();
            vec![volume_step(name, storage::docker_size(&volume.size), true)]
        }
        "containers.remove_network" => {
            let id = need(subject, "network")?;
            if !deecure_core::fix::is_docker_id(id) {
                return Err("not a Docker network ID".into());
            }
            let (_, networks) = containers::containers_and_networks(&agent.root).await?;
            let net = networks
                .into_iter()
                .find(|n| n.id == id)
                .ok_or("this network is not there any more")?;
            if net.builtin {
                return Err(format!(
                    "{} is Docker's own network, and Docker does not allow removing it",
                    net.name
                ));
            }
            if !net.containers.is_empty() {
                return Err(format!(
                    "{} is used by {}. Remove those containers first.",
                    net.name,
                    net.containers.join(", ")
                ));
            }
            subtitle = net.name.clone();
            vec![step(
                "network",
                &format!("Remove network {}", net.name),
                "No container uses it. A Docker Compose project makes its network again on the next docker compose up.".into(),
                None,
                Undo::None,
                true,
                format!("docker network rm {}", net.name),
                Call::RemoveNetwork {
                    id: net.id,
                    name: net.name,
                },
            )]
        }
        "containers.clean_up" => {
            let stopped = containers::stopped(&agent.root).await;
            let (all, networks) = containers::containers_and_networks(&agent.root).await?;
            let (images, volumes, cache) = containers::images_and_volumes(&agent.root).await?;
            subtitle = "What Docker keeps that nothing uses".into();
            let removed: Vec<&str> = stopped.iter().map(|(c, _)| c.name.as_str()).collect();
            let mut steps = stopped_steps(stopped.clone());
            let unused_images: Vec<_> = images.iter().filter(|i| i.containers == 0).collect();
            if !unused_images.is_empty() || !removed.is_empty() {
                steps.push(step(
                    "images",
                    "Remove unused images",
                    format!(
                        "{} no container uses, and those only the removed containers used. docker pull gets an image from a registry again; one built here needs a new build.",
                        count_words(unused_images.len(), "image")
                    ),
                    Some(
                        unused_images
                            .iter()
                            .map(|i| storage::docker_size(&i.unique_size))
                            .sum(),
                    ),
                    Undo::Regenerates,
                    true,
                    "docker image prune --all --force".into(),
                    Call::DockerPruneImages,
                ));
            }
            let cache_size: u64 = cache
                .iter()
                .filter(|c| !c.in_use)
                .map(|c| storage::docker_size(&c.size))
                .sum();
            if cache.iter().any(|c| !c.in_use) {
                steps.push(step(
                    "build-cache",
                    "Clear the build cache",
                    "Layers kept from earlier builds; the next build makes what it needs.".into(),
                    Some(cache_size),
                    Undo::Regenerates,
                    true,
                    "docker builder prune --force".into(),
                    Call::DockerPruneBuildCache,
                ));
            }
            // Networks only the removed containers joined go too.
            let spare: Vec<&str> = networks
                .iter()
                .filter(|n| {
                    !n.builtin && n.containers.iter().all(|c| removed.contains(&c.as_str()))
                })
                .map(|n| n.name.as_str())
                .collect();
            if !spare.is_empty() {
                steps.push(step(
                    "networks",
                    "Remove unused networks",
                    format!("{}. A Docker Compose project makes its network again on the next docker compose up.", spare.join(", ")),
                    None,
                    Undo::None,
                    true,
                    "docker network prune --force".into(),
                    Call::DockerPruneNetworks,
                ));
            }
            // Volumes hold data: listed one by one, and never ticked.
            for v in volumes
                .iter()
                .filter(|v| v.links == 0 && !all.iter().any(|c| c.volumes.contains(&v.name)))
            {
                steps.push(volume_step(&v.name, storage::docker_size(&v.size), false));
            }
            steps
        }
        "containers.start_docker" | "containers.stop_docker" => {
            let boot = match need(subject, "choice (now or boot)")? {
                "now" => false,
                "boot" => true,
                other => return Err(format!("'{other}' is not now or boot")),
            };
            let engine = containers::engine(&agent.root).await.ok_or(
                "Docker's service is not on this computer, so DeeCure cannot start or stop it",
            )?;
            let start = action == "containers.start_docker";
            subtitle = "docker.service".into();
            let units = "docker.socket docker.service";
            let later = match engine.starts {
                DockerStart::AtBoot => "Docker starts again at the next boot.",
                DockerStart::OnUse => {
                    "After the next restart of the computer, Docker starts again when a program uses it."
                }
                DockerStart::Off => {
                    "Docker does not start by itself, so it stays off until you start it."
                }
            };
            let (title, description, command, call) = match (start, boot) {
                (true, false) => {
                    if engine.running {
                        return Err("Docker is already running".into());
                    }
                    (
                        "Start Docker now",
                        match engine.starts {
                            DockerStart::AtBoot => "It also starts at every boot.",
                            DockerStart::OnUse => "Nothing changes about when it starts by itself.",
                            DockerStart::Off => {
                                "Only until the computer restarts: Docker does not start by itself."
                            }
                        }
                        .to_owned(),
                        format!("sudo systemctl start {units}"),
                        Call::SetDocker {
                            running: true,
                            start: None,
                            before: None,
                            was_running: None,
                        },
                    )
                }
                (true, true) => {
                    if engine.running && engine.starts == DockerStart::AtBoot {
                        return Err("Docker already runs and starts at boot".into());
                    }
                    (
                        "Start Docker now and at every boot",
                        "Containers set to restart start with it.".to_owned(),
                        format!("sudo systemctl enable {units} && sudo systemctl start {units}"),
                        Call::SetDocker {
                            running: true,
                            start: Some(DockerStart::AtBoot),
                            before: Some(engine.starts),
                            was_running: Some(engine.running),
                        },
                    )
                }
                (false, boot) => {
                    if !engine.running && (!boot || engine.starts == DockerStart::Off) {
                        return Err(if boot {
                            "Docker is already off".into()
                        } else {
                            "Docker is not running".into()
                        });
                    }
                    let names = containers::running_names(&agent.root).await;
                    let mut description = if names.is_empty() {
                        "No container is running. ".to_owned()
                    } else {
                        format!("These containers stop: {}. ", names.join(", "))
                    };
                    description.push_str(if boot {
                        "Docker does not start at boot, or when a program uses it, until you turn it on again."
                    } else {
                        later
                    });
                    if boot {
                        (
                            "Stop Docker and do not start it by itself",
                            description,
                            format!(
                                "sudo systemctl disable {units} && sudo systemctl stop {units}"
                            ),
                            Call::SetDocker {
                                running: false,
                                start: Some(DockerStart::Off),
                                before: Some(engine.starts),
                                was_running: Some(engine.running),
                            },
                        )
                    } else {
                        (
                            "Stop Docker now",
                            description,
                            format!("sudo systemctl stop {units}"),
                            Call::SetDocker {
                                running: false,
                                start: None,
                                before: None,
                                was_running: None,
                            },
                        )
                    }
                }
            };
            vec![step(
                "docker",
                title,
                description,
                None,
                Undo::Full,
                true,
                command,
                call,
            )]
        }
        "power.set_profile" => {
            let profile = need(subject, "power mode")?;
            if !["power-saver", "balanced", "performance"].contains(&profile) {
                return Err(format!("unknown power mode '{profile}'"));
            }
            subtitle = profile.to_owned();
            vec![step(
                "profile",
                &format!("Switch to {profile}"),
                "power-profiles-daemon".into(),
                None,
                Undo::Full,
                true,
                format!("powerprofilesctl set {profile}"),
                Call::SetPowerProfile {
                    profile: profile.to_owned(),
                },
            )]
        }
        "power.set_battery_action" => {
            subtitle = "UPower · /etc/UPower/UPower.conf".into();
            vec![step(
                "upower",
                "Power off cleanly at 5%",
                "Prevents sudden shutdowns that can lose work".into(),
                None,
                Undo::Full,
                true,
                "PercentageAction=5, CriticalPowerAction=PowerOff".into(),
                Call::SetBatteryAction {
                    action: "PowerOff".into(),
                    percent: 5,
                },
            )]
        }
        "power.set_charge_limits" => {
            // `BAT0:75:80`, or `BAT0:-:80` for a battery with only a stop limit.
            let raw = need(subject, "battery:start:stop")?;
            let parts: Vec<&str> = raw.split(':').collect();
            let [battery, start, stop] = parts.as_slice() else {
                return Err("the subject is battery:start:stop".into());
            };
            let stop: u32 = stop.parse().map_err(|_| "the stop limit is not a number")?;
            let start: Option<u32> = if *start == "-" {
                None
            } else {
                Some(
                    start
                        .parse()
                        .map_err(|_| "the start limit is not a number")?,
                )
            };
            let dir = format!("/sys/class/power_supply/{battery}");
            subtitle = format!("{battery} · {dir}");
            let text = match start {
                Some(s) => format!("Charge from below {s}% up to {stop}%"),
                None => format!("Stop charging at {stop}%"),
            };
            let command = match start {
                Some(s) => format!(
                    "echo {s} | sudo tee {dir}/charge_control_start_threshold; echo {stop} | sudo tee {dir}/charge_control_end_threshold"
                ),
                None => format!("echo {stop} | sudo tee {dir}/charge_control_end_threshold"),
            };
            let mut steps = vec![step(
                "charge-limits",
                &text,
                "Keeping a battery below full slows its wear. DeeCure sets it again at each start."
                    .into(),
                None,
                Undo::Full,
                true,
                command,
                Call::SetChargeLimits {
                    battery: (*battery).to_owned(),
                    start,
                    stop,
                },
            )];
            // A battery with a Custom charge mode follows the limit only in that mode (a Dell
            // in Standard or Adaptive charges to 100%), so the limit alone would do nothing.
            let mode = agent
                .root
                .read(&format!("{dir}/charge_types"))
                .ok()
                .map(|t| crate::inventory::power_detail::choice(&t));
            if stop < 100
                && let Some(now) = crate::inventory::power_detail::limit_needs_custom(mode.as_ref())
            {
                steps.push(step(
                    "charge-mode-custom",
                    "Use the Custom charge mode, so the limit works",
                    format!(
                        "Now: {now}. This battery stops at the limit only in the Custom charge mode; in any other mode it charges to 100%."
                    ),
                    None,
                    Undo::Full,
                    true,
                    format!("echo Custom | sudo tee {dir}/charge_types"),
                    Call::SetChargeMode {
                        battery: (*battery).to_owned(),
                        mode: "Custom".into(),
                    },
                ));
            }
            steps
        }
        "power.set_charge_mode" => {
            let raw = need(subject, "battery:mode")?;
            let (battery, mode) = raw.split_once(':').ok_or("the subject is battery:mode")?;
            subtitle = format!("{battery} · charge_types");
            vec![step(
                "charge-mode",
                &format!("Use the {mode} charge mode"),
                "The firmware's own charging behaviour".into(),
                None,
                Undo::Full,
                true,
                format!("echo {mode} | sudo tee /sys/class/power_supply/{battery}/charge_types"),
                Call::SetChargeMode {
                    battery: battery.to_owned(),
                    mode: mode.to_owned(),
                },
            )]
        }
        "power.set_turbo" => {
            let on = on_off(need(subject, "on|off")?)?;
            let intel = agent
                .root
                .path("/sys/devices/system/cpu/intel_pstate/no_turbo")
                .exists();
            subtitle = "Kept after restart".into();
            let command = if intel {
                format!(
                    "echo {} | sudo tee /sys/devices/system/cpu/intel_pstate/no_turbo",
                    if on { 0 } else { 1 }
                )
            } else {
                format!(
                    "echo {} | sudo tee /sys/devices/system/cpu/cpufreq/boost",
                    if on { 1 } else { 0 }
                )
            };
            vec![step(
                "turbo",
                if on {
                    "Turn turbo on"
                } else {
                    "Turn turbo off"
                },
                if on {
                    "Full speed when busy, more heat and power".into()
                } else {
                    "Lower top speed, less heat, longer battery".into()
                },
                None,
                Undo::Full,
                true,
                command,
                Call::SetTurbo { on },
            )]
        }
        "power.set_device_wakeup" | "power.set_device_power_saving" => {
            let raw = need(subject, "device|on|off")?;
            let (device, state) = raw.rsplit_once('|').ok_or("the subject is device|on|off")?;
            let on = on_off(state)?;
            subtitle = format!("/sys/devices/{device} · kept after restart");
            if action == "power.set_device_wakeup" {
                vec![step(
                    "wakeup",
                    if on {
                        "Allow it to wake the computer"
                    } else {
                        "Stop it waking the computer"
                    },
                    "From suspend".into(),
                    None,
                    Undo::Full,
                    true,
                    format!(
                        "echo {} | sudo tee /sys/devices/{device}/power/wakeup",
                        if on { "enabled" } else { "disabled" }
                    ),
                    Call::SetDeviceWakeup {
                        device: device.to_owned(),
                        enabled: on,
                    },
                )]
            } else {
                vec![step(
                    "power-saving",
                    if on {
                        "Let it save power when idle"
                    } else {
                        "Keep it always awake"
                    },
                    "Runtime power management".into(),
                    None,
                    Undo::Full,
                    true,
                    format!(
                        "echo {} | sudo tee /sys/devices/{device}/power/control",
                        if on { "auto" } else { "on" }
                    ),
                    Call::SetDevicePowerSaving {
                        device: device.to_owned(),
                        on,
                    },
                )]
            }
        }
        "power.set_keyboard_backlight" => {
            let level: u32 = need(subject, "level")?
                .parse()
                .map_err(|_| "the level is not a number")?;
            subtitle = "UPower".into();
            vec![step(
                "kbd",
                &format!("Set the keyboard backlight to level {level}"),
                String::new(),
                None,
                Undo::Full,
                true,
                format!(
                    "busctl call org.freedesktop.UPower /org/freedesktop/UPower/KbdBacklight org.freedesktop.UPower.KbdBacklight SetBrightness i {level}"
                ),
                Call::SetKeyboardBacklight { level },
            )]
        }
        "power.set_battery_cpu_limit" => {
            let raw = need(subject, "percent|off")?;
            let percent = if raw == "off" {
                None
            } else {
                let p: u32 = raw.parse().map_err(|_| "the limit is not a number")?;
                if !(30..=99).contains(&p) {
                    return Err("the limit must be between 30 and 99%".into());
                }
                Some(p)
            };
            subtitle = "Set again at each plug in, unplug, and start".into();
            vec![step(
                "cpu-limit",
                &match percent {
                    Some(p) => format!("On battery, run the CPU at most at {p}% of its top speed"),
                    None => "Remove the CPU speed limit on battery".into(),
                },
                "On mains power the CPU keeps its full speed. A lower top speed means less heat \
                 and longer battery, and heavy work takes longer."
                    .into(),
                None,
                Undo::Full,
                true,
                match percent {
                    Some(p) => format!(
                        "for p in /sys/devices/system/cpu/cpufreq/policy*; do echo $(( $(cat $p/cpuinfo_max_freq) * {p} / 100 )) | sudo tee $p/scaling_max_freq; done   # on battery only"
                    ),
                    None => "for p in /sys/devices/system/cpu/cpufreq/policy*; do cat $p/cpuinfo_max_freq | sudo tee $p/scaling_max_freq; done".into(),
                },
                Call::SetBatteryCpuLimit { percent },
            )]
        }
        "power.set_aspm_policy" | "power.set_suspend_mode" => {
            let raw = need(subject, "value|try|keep")?;
            let (value, how) = raw.split_once('|').ok_or("the subject is value|try|keep")?;
            let keep = match how {
                "try" => false,
                "keep" => true,
                _ => return Err(format!("'{how}' is not try or keep")),
            };
            let aspm = action == "power.set_aspm_policy";
            let allowed: &[&str] = if aspm {
                &["default", "performance", "powersave", "powersupersave"]
            } else {
                &["s2idle", "shallow", "deep"]
            };
            if !allowed.contains(&value) {
                return Err(format!("unknown value '{value}'"));
            }
            subtitle = if keep {
                "Kept after restart".into()
            } else {
                "For this session only: try it, then keep it if all works".into()
            };
            let (file, title, about) = if aspm {
                (
                    "/sys/module/pcie_aspm/parameters/policy",
                    format!("Use the {value} PCIe power saving policy"),
                    "Lets PCIe links (Wi-Fi, drives, graphics) sleep when idle. Some devices \
                     misbehave with more saving; a restart puts it back while it is not kept.",
                )
            } else {
                (
                    "/sys/power/mem_sleep",
                    format!("Use {value} suspend"),
                    "deep turns off more and uses less battery while suspended, but some laptops \
                     do not wake from it. Suspend and wake once to test; if it does not wake, \
                     hold the power button, and after the restart it is back.",
                )
            };
            vec![step(
                if aspm { "aspm" } else { "suspend" },
                &title,
                about.into(),
                None,
                Undo::Full,
                true,
                format!("echo {value} | sudo tee {file}"),
                if aspm {
                    Call::SetAspmPolicy {
                        policy: value.to_owned(),
                        keep,
                    }
                } else {
                    Call::SetSuspendMode {
                        mode: value.to_owned(),
                        keep,
                    }
                },
            )]
        }
        "system.update_deecure" => {
            let version = need(subject, "version")?.to_owned();
            if !deecure_core::update::valid_version(&version) {
                return Err(format!("'{version}' is not a DeeCure version"));
            }
            // A window from before the update can still offer it (the helper would refuse it
            // after the password); say what to do instead of asking for the password.
            if deecure_core::update::compare(&version, deecure_core::VERSION)
                != Some(std::cmp::Ordering::Greater)
            {
                return Err(format!(
                    "DeeCure {} is already installed, and {version} is not newer. Close DeeCure and open it again to use the installed version.",
                    deecure_core::VERSION
                ));
            }
            subtitle = format!("DeeCure {} to {version}", deecure_core::VERSION);
            vec![step(
                "update",
                &format!("Install DeeCure {version}"),
                "Downloads it from DeeCure's GitHub release page, checks each package against the release's checksums and its own name and version, then installs it with apt. The open window then opens the new version by itself.".into(),
                None,
                Undo::None,
                true,
                format!(
                    "sudo apt-get install ./deecure_{}_amd64.deb   # after the checksum check",
                    deecure_core::update::deb_version(&version)
                ),
                Call::InstallUpdate { version },
            )]
        }
        "system.set_auto_update" => {
            let on = on_off(need(subject, "on|off")?)?;
            let settings =
                crate::updates::settings(&store::lock(&agent.store)).map_err(|e| e.to_string())?;
            subtitle = "deecure-update.timer".into();
            vec![step(
                "auto-update",
                if on {
                    "Install DeeCure updates by themselves"
                } else {
                    "Ask before installing DeeCure updates"
                },
                if on {
                    "A small timer looks for a new release and installs it with the same checks, not on a metered connection. You get a notification afterwards.".into()
                } else {
                    "The timer stops installing; DeeCure tells you about new releases instead."
                        .into()
                },
                None,
                Undo::Full,
                true,
                if on {
                    "echo '{\"auto\": true}' | sudo tee /etc/deecure/update.json".into()
                } else {
                    "sudo rm /etc/deecure/update.json".into()
                },
                Call::SetAutoUpdate {
                    on,
                    check: settings.check,
                    channel: settings.channel,
                },
            )]
        }
        "power.set_battery_turbo" => {
            let on = on_off(need(subject, "on|off")?)?;
            subtitle = "Set again at each plug in, unplug, and start".into();
            vec![step(
                "battery-turbo",
                if on {
                    "Allow turbo on battery again"
                } else {
                    "Turn turbo off while on battery"
                },
                "On mains, turbo follows your turbo setting (on unless you turned it off). Off on battery: lower top speed, less heat, longer battery.".into(),
                None,
                Undo::Full,
                true,
                format!(
                    "on battery: echo {} | sudo tee /sys/devices/system/cpu/intel_pstate/no_turbo",
                    if on { 0 } else { 1 }
                ),
                Call::SetBatteryTurbo { on },
            )]
        }
        "power.set_battery_saver" => {
            let on = on_off(need(subject, "on|off")?)?;
            subtitle = "DeeCure switches the power mode as you, no password".into();
            vec![step(
                "battery-saver",
                if on {
                    "Use Power saver on battery"
                } else {
                    "Stop switching to Power saver on battery"
                },
                if on {
                    "When you unplug the charger, the power mode changes to Power saver. When you plug it in again, it goes back to the mode you had. If the laptop is on battery now, Power saver turns on within a few seconds. If you pick another mode yourself, DeeCure leaves it until the next unplug."
                } else {
                    "The power mode stays as you set it. If DeeCure turned on Power saver, it goes back to the mode you had."
                }
                .into(),
                None,
                Undo::Full,
                true,
                format!(
                    "on unplug: powerprofilesctl set power-saver ({})",
                    if on { "on" } else { "off" }
                ),
                Call::SetBatterySaver { on },
            )]
        }
        "power.save_when_away" => {
            let gs = crate::inventory::power::gsetting;
            let power = "org.gnome.settings-daemon.plugins.power";
            let num = |v: Option<String>| v.and_then(|v| v.parse::<u32>().ok());
            let screen_now = num(gs("org.gnome.desktop.session", "idle-delay").await);
            let sleep_type = gs(power, "sleep-inactive-battery-type").await;
            let sleep_time = num(gs(power, "sleep-inactive-battery-timeout").await);
            // The same reading as the Optimize item, so the item and this preview agree.
            let sleep_now = crate::inventory::power::sleep_after(sleep_time, sleep_type.as_deref());
            let battery = crate::battery_saver::power_source(&agent.root).is_some();
            let (screen, sleep) =
                crate::inventory::optimize::away_needs(screen_now, sleep_now, battery);
            let lock = gs("org.gnome.desktop.screensaver", "lock-enabled").await;
            let lock_delay = num(gs("org.gnome.desktop.screensaver", "lock-delay").await);
            subtitle = "GNOME settings, as you, no password; untick a step to skip it".into();
            let mut steps = Vec::new();
            if screen.is_some() {
                steps.push(step(
                    "screen-idle",
                    "Turn the screen off after 5 minutes without use",
                    format!(
                        "Now: {}. Only time without keyboard, mouse, or touchpad use counts. A video or a call that asks to keep the screen on still keeps it on.{}",
                        idle_text(screen_now.map(|s| s.to_string()).as_deref()),
                        lock_words(lock.as_deref() == Some("true"), lock_delay)
                    ),
                    None,
                    Undo::Full,
                    true,
                    "gsettings set org.gnome.desktop.session idle-delay 300".into(),
                    Call::SetScreenIdle { seconds: 300 },
                ));
            }
            if sleep.is_some() {
                steps.push(step(
                    "battery-idle-sleep",
                    "Sleep after 15 minutes without use, on battery only",
                    format!(
                        "Now: {}. Playing music or video, a call, or an app that asks to stay awake keeps the laptop awake. On mains nothing changes.",
                        match sleep_now {
                            Some(0) | None => "the laptop never sleeps by itself on battery".to_owned(),
                            Some(_) => format!(
                                "it sleeps after {}",
                                idle_text(sleep_time.map(|s| s.to_string()).as_deref())
                            ),
                        }
                    ),
                    None,
                    Undo::Full,
                    true,
                    "gsettings set org.gnome.settings-daemon.plugins.power sleep-inactive-battery-timeout 900; gsettings set org.gnome.settings-daemon.plugins.power sleep-inactive-battery-type suspend".into(),
                    Call::SetBatteryIdleSleep {
                        action: "suspend".into(),
                        seconds: 900,
                    },
                ));
            }
            // Already done (for example applied a moment ago): an empty plan, which the app
            // shows as "nothing to do", not an error.
            steps
        }
        "storage.cap_journal" => {
            let raw = need(subject, "megabytes|off")?;
            let mb = if raw == "off" {
                None
            } else {
                let m: u32 = raw.parse().map_err(|_| "the cap is not a number")?;
                if !(100..=10_000).contains(&m) {
                    return Err("the cap must be 100-10000 MB".into());
                }
                Some(m)
            };
            subtitle = "Applies to new logs after the next restart".into();
            let file = "/etc/systemd/journald.conf.d/50-deecure-size.conf";
            vec![step(
                "journal-cap",
                &match mb {
                    Some(m) => format!("Keep the system log under {m} MB"),
                    None => "Remove DeeCure's log size cap".into(),
                },
                "journald reads the cap when it starts; the log is shrunk to the cap now.".into(),
                None,
                Undo::Full,
                true,
                match mb {
                    Some(m) => format!(
                        "printf '[Journal]\\nSystemMaxUse={m}M\\n' | sudo tee {file} && sudo journalctl --vacuum-size={m}M"
                    ),
                    None => format!("sudo rm {file}"),
                },
                Call::SetJournalCap { mb },
            )]
        }
        "storage.keep_fewer_snaps" => {
            let keep: u32 = need(subject, "count")?
                .parse()
                .map_err(|_| "the count is not a number")?;
            if !(2..=20).contains(&keep) {
                return Err("snap keeps 2 to 20 versions".into());
            }
            subtitle = "snapd".into();
            vec![step(
                "snap-retain",
                &format!("Keep {keep} versions of each snap"),
                "The running version and one to go back to. Old versions are removed at the next refresh.".into(),
                None,
                Undo::Full,
                true,
                format!("sudo snap set system refresh.retain={keep}"),
                Call::SetSnapRetain { keep },
            )]
        }
        "packages.remove_unused_flatpaks" => {
            let system = match need(subject, "user|system")? {
                "system" => true,
                "user" => false,
                other => return Err(format!("'{other}' is not user or system")),
            };
            let flag = if system { "--system" } else { "--user" };
            subtitle = format!("Flatpak ({})", if system { "system" } else { "your own" });
            vec![step(
                "flatpak-unused",
                "Remove runtimes no installed app uses",
                "An app that needs one later installs it again.".into(),
                None,
                Undo::Regenerates,
                true,
                format!(
                    "{}flatpak uninstall --unused {flag} -y --noninteractive",
                    if system { "sudo " } else { "" }
                ),
                Call::RemoveUnusedFlatpaks { system },
            )]
        }
        "system.raise_file_watches" => {
            let value: u64 = need(subject, "value")?
                .parse()
                .map_err(|_| "the limit is not a number")?;
            if !(8192..=4_194_304).contains(&value) {
                return Err("the limit must be 8192-4194304".into());
            }
            subtitle = "Now and at every start".into();
            vec![step(
                "file-watches",
                &format!("Raise the file-watch limit to {value}"),
                "Each watch uses about 1 KB of kernel memory only when an app uses it.".into(),
                None,
                Undo::Full,
                true,
                format!(
                    "echo 'fs.inotify.max_user_watches = {value}' | sudo tee /etc/sysctl.d/60-deecure-inotify.conf && sudo sysctl -w fs.inotify.max_user_watches={value}"
                ),
                Call::SetFileWatchLimit { value, keep: true },
            )]
        }
        "system.enable_zswap" => {
            let on = on_off(need(subject, "on|off")?)?;
            subtitle = "Kept after restart".into();
            vec![step(
                "zswap",
                if on {
                    "Turn on compressed swap (zswap)"
                } else {
                    "Turn off compressed swap (zswap)"
                },
                "Memory that would go to the swap file is first kept compressed in RAM.".into(),
                None,
                Undo::Full,
                true,
                format!(
                    "echo {} | sudo tee /sys/module/zswap/parameters/enabled",
                    if on { "Y" } else { "N" }
                ),
                Call::SetZswap { on },
            )]
        }
        "storage.set_disk_scheduler" => {
            let raw = need(subject, "disk|scheduler")?;
            let (disk, scheduler) = raw.split_once('|').ok_or("the subject is disk|scheduler")?;
            if !["mq-deadline", "bfq", "none"].contains(&scheduler) {
                return Err(format!("unknown scheduler '{scheduler}'"));
            }
            subtitle = format!("/dev/{disk} · kept after restart");
            vec![step(
                "scheduler",
                &format!("Use the {scheduler} scheduler for {disk}"),
                "A hard disk is faster when requests go in disk order.".into(),
                None,
                Undo::Full,
                true,
                format!("echo {scheduler} | sudo tee /sys/block/{disk}/queue/scheduler"),
                Call::SetDiskScheduler {
                    disk: disk.to_owned(),
                    scheduler: scheduler.to_owned(),
                },
            )]
        }
        "packages.finish_setup" => {
            subtitle = "dpkg".into();
            vec![step(
                "dpkg-configure",
                "Finish package installs that stopped half way",
                "Keeps your own settings files when a package asks.".into(),
                None,
                Undo::None,
                true,
                "sudo dpkg --force-confdef --force-confold --configure -a".into(),
                Call::FinishPackageSetup,
            )]
        }
        "packages.install_driver" => {
            let package = need(subject, "package")?.to_owned();
            subtitle = "From Ubuntu's archive".into();
            vec![step(
                "install",
                &format!("Install {package}"),
                format!("To take it back, remove {package} in Packages."),
                None,
                Undo::None,
                true,
                format!("sudo apt-get install {package}"),
                Call::InstallPackages {
                    packages: vec![package.clone()],
                },
            )]
        }
        "system.rebuild_dkms" => {
            let kernel = need(subject, "kernel")?.to_owned();
            subtitle = format!("Kernel {kernel}");
            vec![step(
                "dkms",
                &format!("Build the extra drivers for kernel {kernel}"),
                "Only adds the missing builds.".into(),
                None,
                Undo::Regenerates,
                true,
                format!("sudo dkms autoinstall -k {kernel}"),
                Call::RebuildDkms { kernel },
            )]
        }
        "system.update_firmware" => {
            let device = need(subject, "device id")?.to_owned();
            subtitle = "fwupd (asks for your password itself)".into();
            vec![step(
                "firmware",
                "Install the firmware update",
                "Some firmware cannot go back to an older version, and some updates finish during a restart.".into(),
                None,
                Undo::None,
                true,
                format!("fwupdmgr update {device}"),
                Call::UpdateFirmware { device },
            )]
        }
        "power.set_lid_action" => {
            let raw = need(subject, "battery|power")?;
            let (battery, power) = raw.split_once('|').ok_or("the subject is battery|power")?;
            let name = |v: &str| match v {
                "suspend" => Ok("suspend"),
                "lock" => Ok("lock the screen"),
                "ignore" => Ok("do nothing"),
                "poweroff" => Ok("power off"),
                "default" => Ok("use the system's own setting"),
                _ => Err(format!("unknown lid action '{v}'")),
            };
            let (b, p) = (name(battery)?, name(power)?);
            subtitle = "Applies after the next restart".into();
            let file = "/etc/systemd/logind.conf.d/50-deecure-lid.conf";
            let command = if battery == "default" && power == "default" {
                format!("sudo rm {file}")
            } else {
                let mut lines = String::from("[Login]\\n");
                if battery != "default" {
                    lines += &format!("HandleLidSwitch={battery}\\n");
                }
                if power != "default" {
                    lines += &format!("HandleLidSwitchExternalPower={power}\\n");
                }
                format!(
                    "sudo mkdir -p /etc/systemd/logind.conf.d && printf '{lines}' | sudo tee {file}"
                )
            };
            vec![step(
                "lid",
                &format!("Closing the lid: on battery {b}, plugged in {p}"),
                "logind reads this when it starts, so it applies after the next restart. \
                 With an external screen connected, the desktop decides instead."
                    .into(),
                None,
                Undo::Full,
                true,
                command,
                Call::SetLidAction {
                    on_battery: battery.to_owned(),
                    on_power: power.to_owned(),
                },
            )]
        }
        "power.set_radio" => {
            let raw = need(subject, "kind|on|off")?;
            let (kind, state) = raw.split_once('|').ok_or("the subject is kind|on|off")?;
            if !["wlan", "bluetooth", "wwan"].contains(&kind) {
                return Err(format!("unknown radio '{kind}'"));
            }
            let on = on_off(state)?;
            let name = match kind {
                "wlan" => "Wi-Fi",
                "bluetooth" => "Bluetooth",
                _ => "Mobile broadband",
            };
            subtitle = "rfkill".into();
            vec![step(
                "radio",
                &format!("Turn {name} {}", if on { "on" } else { "off" }),
                String::new(),
                None,
                Undo::Full,
                true,
                format!("rfkill {} {kind}", if on { "unblock" } else { "block" }),
                Call::SetRadio {
                    kind: kind.to_owned(),
                    on,
                },
            )]
        }
        "power.set_wifi_power_save" => {
            let raw = need(subject, "uuid|on|off|default")?;
            let (uuid, state) = raw
                .rsplit_once('|')
                .ok_or("the subject is uuid|on|off|default")?;
            let value = match state {
                "on" => 3,
                "off" => 2,
                "default" => 0,
                other => return Err(format!("unknown state '{other}'")),
            };
            subtitle = "NetworkManager · applies the next time Wi-Fi connects".into();
            vec![step(
                "wifi-powersave",
                match value {
                    3 => "Turn Wi-Fi power saving on",
                    2 => "Turn Wi-Fi power saving off",
                    _ => "Use the default Wi-Fi power saving",
                },
                "Saves battery, but can add a little delay".into(),
                None,
                Undo::Full,
                true,
                format!("nmcli connection modify {uuid} 802-11-wireless.powersave {value}"),
                Call::SetWifiPowerSave {
                    uuid: uuid.to_owned(),
                    value,
                },
            )]
        }
        other => match repairs::plan(agent, other, subject).await {
            Some(repair) => {
                let repair = repair?;
                subtitle = repair.subtitle;
                rule = repair.rule.and_then(|id| RuleId::new(id).ok());
                repair.steps
            }
            None => return Err(format!("no planner for '{other}'")),
        },
    };
    Ok(Plan {
        action: id,
        title,
        subtitle,
        rule,
        subject: subject.map(str::to_owned),
        steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::SystemRoot;
    use crate::store::Store;
    use std::sync::{Arc, Mutex};

    #[test]
    fn the_lock_sentence_follows_the_lock_delay() {
        assert_eq!(lock_words(false, Some(0)), "");
        assert_eq!(
            lock_words(true, Some(0)),
            " Your screen lock is on, so the screen also locks when it turns off."
        );
        assert_eq!(
            lock_words(true, Some(300)),
            " Your screen lock is on: the screen locks 5 minutes after it turns off."
        );
        assert!(lock_words(true, None).ends_with("or soon after."));
    }

    fn agent() -> Arc<Agent> {
        Agent::new(
            Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
            SystemRoot::real(),
        )
    }

    #[test]
    fn every_action_is_a_valid_id() {
        for (a, _, _) in ACTIONS {
            assert!(FixActionId::new(*a).is_ok(), "{a}");
        }
    }

    #[tokio::test]
    async fn a_limit_also_sets_custom_when_the_battery_needs_it() {
        let root = |name: &str, modes: &'static str| {
            Agent::new(
                Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
                crate::collect::test_support::fixture_root(
                    name,
                    &[
                        ("/sys/class/power_supply/BAT0/type", "Battery\n"),
                        (
                            "/sys/class/power_supply/BAT0/charge_control_end_threshold",
                            "100\n",
                        ),
                        ("/sys/class/power_supply/BAT0/charge_types", modes),
                    ],
                ),
            )
        };
        let ops = |p: Plan| p.steps.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        // A Dell in Standard: the limit, then Custom.
        let dell = root("limit-dell", "[Standard] Adaptive Custom Fast\n");
        let p = plan(&dell, "power.set_charge_limits", Some("BAT0:-:80"))
            .await
            .unwrap();
        assert_eq!(
            p.steps[1].call,
            Call::SetChargeMode {
                battery: "BAT0".into(),
                mode: "Custom".into()
            }
        );
        assert_eq!(ops(p), ["charge-limits", "charge-mode-custom"]);
        // Already in Custom, or back to Full (100%): the limit alone.
        let custom = root("limit-custom", "Standard Adaptive [Custom]\n");
        let p = plan(&custom, "power.set_charge_limits", Some("BAT0:-:80"));
        assert_eq!(ops(p.await.unwrap()), ["charge-limits"]);
        let p = plan(&dell, "power.set_charge_limits", Some("BAT0:-:100"));
        assert_eq!(ops(p.await.unwrap()), ["charge-limits"]);
    }

    #[tokio::test]
    async fn power_controls_read_their_subjects() {
        let a = agent();
        let call = |p: Plan| p.steps[0].call.clone();
        assert_eq!(
            call(
                plan(&a, "power.set_charge_limits", Some("BAT0:75:80"))
                    .await
                    .unwrap()
            ),
            Call::SetChargeLimits {
                battery: "BAT0".into(),
                start: Some(75),
                stop: 80
            }
        );
        assert_eq!(
            call(
                plan(&a, "power.set_charge_limits", Some("BAT0:-:80"))
                    .await
                    .unwrap()
            ),
            Call::SetChargeLimits {
                battery: "BAT0".into(),
                start: None,
                stop: 80
            }
        );
        assert_eq!(
            call(
                plan(
                    &a,
                    "power.set_device_wakeup",
                    Some("pci0000:00/0000:00:14.0|off")
                )
                .await
                .unwrap()
            ),
            Call::SetDeviceWakeup {
                device: "pci0000:00/0000:00:14.0".into(),
                enabled: false
            },
            "device paths keep their colons"
        );
        assert_eq!(
            call(
                plan(
                    &a,
                    "power.set_wifi_power_save",
                    Some("0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d|off")
                )
                .await
                .unwrap()
            ),
            Call::SetWifiPowerSave {
                uuid: "0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d".into(),
                value: 2
            }
        );
        assert_eq!(
            call(plan(&a, "power.set_turbo", Some("off")).await.unwrap()),
            Call::SetTurbo { on: false }
        );
        assert_eq!(
            call(
                plan(&a, "power.set_battery_cpu_limit", Some("60"))
                    .await
                    .unwrap()
            ),
            Call::SetBatteryCpuLimit { percent: Some(60) }
        );
        assert_eq!(
            call(
                plan(&a, "power.set_battery_cpu_limit", Some("off"))
                    .await
                    .unwrap()
            ),
            Call::SetBatteryCpuLimit { percent: None }
        );
        assert_eq!(
            call(
                plan(&a, "power.set_suspend_mode", Some("deep|try"))
                    .await
                    .unwrap()
            ),
            Call::SetSuspendMode {
                mode: "deep".into(),
                keep: false
            }
        );
        assert_eq!(
            call(
                plan(&a, "power.set_aspm_policy", Some("powersave|keep"))
                    .await
                    .unwrap()
            ),
            Call::SetAspmPolicy {
                policy: "powersave".into(),
                keep: true
            }
        );
        let lid = plan(&a, "power.set_lid_action", Some("suspend|lock"))
            .await
            .unwrap();
        assert!(
            lid.steps[0]
                .command
                .contains("HandleLidSwitch=suspend\\nHandleLidSwitchExternalPower=lock")
        );
        assert_eq!(
            call(lid),
            Call::SetLidAction {
                on_battery: "suspend".into(),
                on_power: "lock".into()
            }
        );
        assert!(
            plan(&a, "power.set_lid_action", Some("default|default"))
                .await
                .unwrap()
                .steps[0]
                .command
                .starts_with("sudo rm ")
        );
        for (action, subject, want) in [
            (
                "power.set_battery_turbo",
                Some("off"),
                Call::SetBatteryTurbo { on: false },
            ),
            (
                "power.set_battery_saver",
                Some("on"),
                Call::SetBatterySaver { on: true },
            ),
            (
                "storage.cap_journal",
                Some("500"),
                Call::SetJournalCap { mb: Some(500) },
            ),
            (
                "storage.cap_journal",
                Some("off"),
                Call::SetJournalCap { mb: None },
            ),
            (
                "storage.keep_fewer_snaps",
                Some("2"),
                Call::SetSnapRetain { keep: 2 },
            ),
            (
                "packages.remove_unused_flatpaks",
                Some("user"),
                Call::RemoveUnusedFlatpaks { system: false },
            ),
            (
                "system.raise_file_watches",
                Some("524288"),
                Call::SetFileWatchLimit {
                    value: 524_288,
                    keep: true,
                },
            ),
            (
                "system.enable_zswap",
                Some("on"),
                Call::SetZswap { on: true },
            ),
            (
                "storage.set_disk_scheduler",
                Some("sda|mq-deadline"),
                Call::SetDiskScheduler {
                    disk: "sda".into(),
                    scheduler: "mq-deadline".into(),
                },
            ),
            ("packages.finish_setup", None, Call::FinishPackageSetup),
            (
                "packages.restore",
                Some("python3"),
                Call::RestorePackages {
                    packages: vec!["python3".into(), "python3-minimal".into()],
                },
            ),
            (
                "packages.restore",
                Some("gdm3"),
                Call::RestorePackages {
                    packages: vec!["gdm3".into()],
                },
            ),
            ("packages.refresh_lists", None, Call::RefreshPackageLists),
            (
                "packages.unhold",
                Some("linux-firmware"),
                Call::SetPackageHold {
                    package: "linux-firmware".into(),
                    held: false,
                },
            ),
            (
                "packages.disable_source",
                Some("/etc/apt/sources.list.d/mongodb-org-6.0.list"),
                Call::SetAptSource {
                    file: "mongodb-org-6.0.list".into(),
                    enabled: false,
                },
            ),
            (
                "packages.install_snap_base",
                Some("core22"),
                Call::InstallSnap {
                    name: "core22".into(),
                },
            ),
            (
                "system.set_graphical_target",
                None,
                Call::SetDefaultTarget {
                    target: "graphical.target".into(),
                },
            ),
            ("system.update_grub", None, Call::UpdateGrub),
            ("system.reset_environment", None, Call::ResetEnvironmentPath),
            (
                "services.unmask",
                Some("NetworkManager.service"),
                Call::UnmaskUnit {
                    unit: "NetworkManager.service".into(),
                },
            ),
            ("accounts.fix_home_owner", None, Call::FixHomeOwnership),
            ("accounts.reset_shell", None, Call::ResetShell),
            (
                "accounts.disable_sudoers_file",
                Some("/etc/sudoers.d/mistake"),
                Call::SetSudoersFile {
                    file: "mistake".into(),
                    enabled: false,
                },
            ),
            (
                "security.reset_permissions",
                Some("/tmp"),
                Call::ResetPermissions {
                    path: "/tmp".into(),
                },
            ),
            ("network.reset_dns", None, Call::ResetResolvConf),
            ("network.add_hosts_name", None, Call::AddHostsName),
            (
                "system.update_deecure",
                Some("99.0.0"),
                Call::InstallUpdate {
                    version: "99.0.0".into(),
                },
            ),
            (
                "system.set_auto_update",
                Some("on"),
                Call::SetAutoUpdate {
                    on: true,
                    check: deecure_core::update::CheckEvery::Daily,
                    channel: deecure_core::update::Channel::Prerelease,
                },
            ),
            (
                "packages.install_driver",
                Some("mesa-va-drivers"),
                Call::InstallPackages {
                    packages: vec!["mesa-va-drivers".into()],
                },
            ),
            (
                "system.rebuild_dkms",
                Some("6.8.0-47-generic"),
                Call::RebuildDkms {
                    kernel: "6.8.0-47-generic".into(),
                },
            ),
        ] {
            assert_eq!(
                call(plan(&a, action, subject).await.unwrap()),
                want,
                "{action}"
            );
        }
        for (action, subject) in [
            ("storage.cap_journal", "10"),
            ("system.update_deecure", "0.1.0; reboot"),
            ("system.update_deecure", "latest"),
            ("system.update_deecure", deecure_core::VERSION),
            ("system.update_deecure", "0.1.0-alpha.4"),
            ("system.set_auto_update", "sometimes"),
            ("storage.keep_fewer_snaps", "1"),
            ("packages.remove_unused_flatpaks", "everyone"),
            ("system.raise_file_watches", "10"),
            ("storage.set_disk_scheduler", "sda|kyber"),
            ("power.set_lid_action", "hibernate|lock"),
            ("power.set_lid_action", "suspend"),
            ("power.set_battery_cpu_limit", "20"),
            ("power.set_battery_cpu_limit", "100"),
            ("power.set_suspend_mode", "deep"),
            ("power.set_suspend_mode", "deep|forever"),
            ("power.set_aspm_policy", "max|try"),
            ("power.set_charge_limits", "BAT0:80"),
            ("power.set_charge_limits", "BAT0:x:80"),
            ("power.set_turbo", "maybe"),
            ("power.set_radio", "nfc|on"),
            ("power.set_device_power_saving", "pci0000:00/0000:00:14.0"),
            ("power.set_keyboard_backlight", "bright"),
            ("power.set_wifi_power_save", "uuid|sometimes"),
            ("packages.restore", "vim"),
            ("packages.restore", "--force"),
            ("packages.unhold", "-a"),
            ("packages.disable_source", "/etc/apt/sources.list"),
            (
                "packages.disable_source",
                "/etc/apt/sources.list.d/../../passwd",
            ),
            ("packages.install_snap_base", "no-such-snap-here"),
            ("packages.install_flatpak_runtime", "org.gnome.Platform"),
            ("storage.fstab_nofail", "/"),
            ("storage.fstab_nofail", "/home"),
            ("system.build_initramfs", "../../etc"),
            ("system.fix_alternative", "../passwd"),
            ("services.unmask", "cron.service"),
            ("accounts.disable_sudoers_file", "/etc/sudoers"),
            ("accounts.disable_sudoers_file", "/etc/sudoers.d/a.b"),
            ("security.reset_permissions", "/home"),
        ] {
            assert!(
                plan(&a, action, Some(subject)).await.is_err(),
                "{action} {subject}"
            );
        }
        assert!(
            !Call::SetRadio {
                kind: "wlan".into(),
                on: true
            }
            .admin()
        );
        assert!(Call::SetTurbo { on: true }.admin());
    }

    #[tokio::test]
    async fn plans_need_their_subject_and_reject_unknown_ones() {
        let a = agent();
        assert!(
            plan(&a, "services.restart", None)
                .await
                .unwrap_err()
                .contains("needs a service")
        );
        assert!(plan(&a, "storage.format_disk", None).await.is_err());
        assert!(plan(&a, "power.set_profile", Some("turbo")).await.is_err());
        // Bad container and Docker subjects are refused before Docker is asked anything.
        for action in ["containers.start", "containers.stop", "containers.restart"] {
            assert!(plan(&a, action, None).await.is_err(), "{action}");
            for id in ["pg-dev", "--all", "abc123"] {
                assert_eq!(
                    plan(&a, action, Some(id)).await.unwrap_err(),
                    "not a Docker container ID",
                    "{action} {id}"
                );
            }
        }
        for (action, bad, why) in [
            (
                "containers.remove_image",
                "postgres:16",
                "not a Docker image ID",
            ),
            (
                "containers.remove_volume",
                "../home",
                "not a Docker volume name",
            ),
            (
                "containers.remove_network",
                "bridge",
                "not a Docker network ID",
            ),
        ] {
            assert!(plan(&a, action, None).await.is_err(), "{action}");
            assert_eq!(plan(&a, action, Some(bad)).await.unwrap_err(), why);
        }
        for action in ["containers.start_docker", "containers.stop_docker"] {
            assert!(
                plan(&a, action, Some("later"))
                    .await
                    .unwrap_err()
                    .contains("not now or boot"),
                "{action}"
            );
        }
        let p = plan(&a, "services.disable", Some("cups.service"))
            .await
            .unwrap();
        assert_eq!(
            p.steps[0].call,
            Call::SetServiceEnabled {
                unit: "cups.service".into(),
                enabled: false
            }
        );
        assert_eq!(p.steps[0].undo, Undo::Full);
        let p = plan(&a, "processes.end", Some("4121:chrome"))
            .await
            .unwrap();
        assert_eq!(
            p.steps[0].call,
            Call::EndProcess {
                pid: 4121,
                name: "chrome".into()
            }
        );
        let p = plan(&a, "security.enable_firewall", None).await.unwrap();
        assert_eq!(
            p.rule.as_ref().map(|r| r.as_str()),
            Some("security.firewall_off")
        );
    }

    #[tokio::test]
    async fn update_plans_come_from_the_updates_inventory() {
        let a = agent();
        let info = UpdatesInfo {
            pending: vec![
                crate::collect::Upgradable {
                    name: "openssl".into(),
                    installed: "1".into(),
                    candidate: "2".into(),
                    origin: "noble-security".into(),
                    security: true,
                    phased: false,
                },
                crate::collect::Upgradable {
                    name: "git".into(),
                    installed: "1".into(),
                    candidate: "2".into(),
                    origin: "noble-updates".into(),
                    security: false,
                    phased: false,
                },
                // Ubuntu has not phased this one in for this computer: it is never installed.
                crate::collect::Upgradable {
                    name: "snapd".into(),
                    installed: "1".into(),
                    candidate: "2".into(),
                    origin: "noble-updates".into(),
                    security: false,
                    phased: true,
                },
            ],
            ..UpdatesInfo::default()
        };
        store::lock(&a.store)
            .add_snapshot_if_changed(&deecure_core::Snapshot {
                kind: SnapshotKind::Updates,
                taken_at: deecure_core::Timestamp(1),
                data: serde_json::to_value(&info).unwrap(),
            })
            .unwrap();
        let p = plan(&a, "security.install_security_updates", None)
            .await
            .unwrap();
        assert_eq!(
            p.steps[0].call,
            Call::UpgradePackages {
                packages: vec!["openssl".into()]
            }
        );
        let p = plan(&a, "system.install_updates", None).await.unwrap();
        assert_eq!(
            p.steps[0].call,
            Call::UpgradePackages {
                packages: vec!["openssl".into(), "git".into()]
            }
        );
    }
}
