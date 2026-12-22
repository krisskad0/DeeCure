// SPDX-License-Identifier: Apache-2.0

//! Plans for the system repairs (docs/01-product/system-breakage/README.md): each puts back
//! Ubuntu's own default for one thing a check found, with the exact command in the preview.

use std::time::Duration;

use deecure_core::fix::{
    self, BASE_SNAPS, Call, RESTORABLE_PACKAGES, SYSTEM_MODES, Step, UNMASKABLE_UNITS, Undo,
};

use super::{need, step};
use crate::context::Agent;
use crate::inventory::command;

const LIMIT: Duration = Duration::from_secs(20);

/// Mount points `nofail` is never added to: the computer needs them to start.
pub const FSTAB_PROTECTED: &[&str] = &["/", "/usr", "/var", "/boot", "/boot/efi", "/home"];

/// Packages a repair must never remove (the same list the helper checks).
const NEVER_REMOVE: &[&str] = &[
    "ubuntu-desktop",
    "ubuntu-desktop-minimal",
    "ubuntu-minimal",
    "ubuntu-standard",
    "gnome-shell",
    "gdm3",
    "network-manager",
    "systemd",
    "sudo",
    "polkitd",
    "dbus",
    "python3",
    "python3-minimal",
    "snapd",
];

/// The plan for one repair action, with the rule it fixes when that is one rule.
pub struct Repair {
    pub subtitle: String,
    pub rule: Option<&'static str>,
    pub steps: Vec<Step>,
}

fn one(subtitle: &str, rule: Option<&'static str>, step: Step) -> Repair {
    Repair {
        subtitle: subtitle.into(),
        rule,
        steps: vec![step],
    }
}

/// True when `apt-cache show` gives the package `Priority: required` in this release.
async fn required(package: &str) -> bool {
    command::output(
        "apt-cache",
        &["show", "--no-all-versions", "--", package],
        LIMIT,
    )
    .await
    .is_some_and(|t| t.lines().any(|l| l.trim() == "Priority: required"))
}

/// The packages `apt-get -s -f install` would remove (`Remv` lines).
pub fn simulated_removals(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|l| l.split_whitespace().next())
        .map(|p| p.split(':').next().unwrap_or(p).to_owned())
        .collect()
}

/// True when the unit is masked (a link to `/dev/null` in `/etc/systemd/system`).
fn masked(agent: &Agent, unit: &str) -> bool {
    std::fs::read_link(agent.root.path(&format!("/etc/systemd/system/{unit}")))
        .is_ok_and(|t| t == std::path::Path::new("/dev/null"))
}

fn installed(agent: &Agent, package: &str) -> bool {
    agent
        .root
        .read("/var/lib/dpkg/status")
        .map(|t| {
            t.split("\n\n").any(|b| {
                b.lines().any(|l| l == format!("Package: {package}"))
                    && b.lines()
                        .any(|l| l.starts_with("Status: ") && l.ends_with(" installed"))
            })
        })
        .unwrap_or(false)
}

fn unmask_step(unit: &str) -> Step {
    step(
        &format!("unmask-{}", unit.replace('.', "-")),
        &format!("Unmask {unit}"),
        "Removes the link to /dev/null that stops it from ever starting.".into(),
        None,
        Undo::None,
        true,
        format!("sudo systemctl unmask {unit}"),
        Call::UnmaskUnit { unit: unit.into() },
    )
}

/// The plan for a repair action, or `None` when the action is not a repair.
pub async fn plan(
    agent: &Agent,
    action: &str,
    subject: Option<&str>,
) -> Option<Result<Repair, String>> {
    let r = match action {
        "packages.restore" => restore(subject).await,
        "packages.fix_dependencies" => fix_dependencies().await.map(|s| Repair {
            subtitle: "apt".into(),
            rule: Some("packages.broken_dependencies"),
            steps: vec![s],
        }),
        "packages.refresh_lists" => Ok(one(
            "apt",
            Some("packages.lists_old"),
            step(
                "update",
                "Refresh the package lists",
                "Downloads the newest lists from every software source. If a source fails, the error shows here.".into(),
                None,
                Undo::None,
                true,
                "sudo apt-get update".into(),
                Call::RefreshPackageLists,
            ),
        )),
        "packages.unhold" => (|| {
            let package = need(subject, "package")?;
            if !fix::is_package_name(package) {
                return Err(format!("'{package}' is not a package name"));
            }
            Ok(one(
                package,
                Some("packages.held_security"),
                step(
                    "unhold",
                    &format!("Remove the hold on {package}"),
                    "Its waiting updates then install with the next updates.".into(),
                    None,
                    Undo::Full,
                    true,
                    format!("sudo apt-mark unhold {package}"),
                    Call::SetPackageHold {
                        package: package.into(),
                        held: false,
                    },
                ),
            ))
        })(),
        "packages.disable_source" => (|| {
            let path = need(subject, "file")?;
            let Some(name) = path.strip_prefix("/etc/apt/sources.list.d/") else {
                return Err(format!(
                    "{path} is not in /etc/apt/sources.list.d; turn that line off by hand with sudoedit {path}"
                ));
            };
            if !fix::is_plain_file_name(name)
                || !(name.ends_with(".list") || name.ends_with(".sources"))
            {
                return Err(format!("'{name}' is not a software source file"));
            }
            Ok(one(
                path,
                Some("packages.source_other_release"),
                step(
                    "disable",
                    &format!("Turn off {name}"),
                    "apt skips the file once its name ends in .disabled. Undo puts the name back.".into(),
                    None,
                    Undo::Full,
                    true,
                    format!("sudo mv {path} {path}.disabled"),
                    Call::SetAptSource {
                        file: name.into(),
                        enabled: false,
                    },
                ),
            ))
        })(),
        "packages.finish_upgrade" => fix_dependencies().await.map(|deps| Repair {
            subtitle: "dpkg and apt".into(),
            rule: Some("packages.upgrade_stopped"),
            steps: vec![
                step(
                    "dpkg-configure",
                    "Finish the package steps that stopped",
                    "Keeps your own settings files when a package asks.".into(),
                    None,
                    Undo::None,
                    true,
                    "sudo dpkg --force-confdef --force-confold --configure -a".into(),
                    Call::FinishPackageSetup,
                ),
                deps,
            ],
        }),
        "packages.start_snapd" => Ok(if installed(agent, "snapd") {
            let mut steps: Vec<Step> = ["snapd.socket", "snapd.service"]
                .into_iter()
                .filter(|u| masked(agent, u))
                .map(unmask_step)
                .collect();
            steps.push(step(
                "enable",
                "Start snapd now and at every start",
                String::new(),
                None,
                Undo::None,
                true,
                "sudo systemctl enable --now snapd.service".into(),
                Call::SetServiceEnabled {
                    unit: "snapd.service".into(),
                    enabled: true,
                },
            ));
            Repair {
                subtitle: "snapd".into(),
                rule: Some("packages.snapd_off"),
                steps,
            }
        } else {
            one(
                "snapd",
                Some("packages.snapd_off"),
                restore_step(vec!["snapd".into()]),
            )
        }),
        "packages.install_snap_base" => (|| {
            let base = need(subject, "base")?;
            // The finding names the app; its base is in the snap's own metadata.
            let base = if BASE_SNAPS.contains(&base) {
                base.to_owned()
            } else {
                let yaml = agent
                    .root
                    .read(&format!("/snap/{base}/current/meta/snap.yaml"))
                    .map_err(|_| format!("{base} is not an installed snap"))?;
                crate::collect::integrity::parse::snap_meta(&yaml).1
            };
            if !BASE_SNAPS.contains(&base.as_str()) {
                return Err(format!("{base} is not a base snap DeeCure installs"));
            }
            Ok(one(
                "Snap Store",
                Some("packages.snap_base_missing"),
                step(
                    "snap",
                    &format!("Install the base snap {base}"),
                    "Apps built on it can then start.".into(),
                    None,
                    Undo::None,
                    true,
                    format!("sudo snap install {base}"),
                    Call::InstallSnap { name: base },
                ),
            ))
        })(),
        "packages.install_flatpak_runtime" => flatpak_runtime(subject).await,
        "storage.fstab_nofail" => (|| {
            let target = need(subject, "mount point")?;
            if FSTAB_PROTECTED.contains(&target) {
                return Err(format!(
                    "{target} is needed to start, so DeeCure does not add nofail; fix the line with sudoedit /etc/fstab"
                ));
            }
            let fstab = agent.root.read("/etc/fstab").unwrap_or_default();
            let line_there = fstab.lines().any(|l| {
                let l = l.trim();
                !l.starts_with('#') && l.split_whitespace().nth(1) == Some(target)
            });
            if !target.starts_with('/') || !line_there {
                return Err(format!("/etc/fstab has no line for {target}"));
            }
            Ok(one(
                "/etc/fstab",
                Some("storage.fstab_error"),
                step(
                    "nofail",
                    &format!("Add nofail to the {target} line"),
                    "The computer then starts even when this disk is missing. A copy of /etc/fstab is kept for the undo.".into(),
                    None,
                    Undo::Full,
                    true,
                    format!("sudoedit /etc/fstab   # add ,nofail to the options of {target}"),
                    Call::SetFstabNofail {
                        target: target.into(),
                    },
                ),
            ))
        })(),
        "system.build_initramfs" => (|| {
            let kernel = need(subject, "kernel")?;
            if !kernel.chars().all(|c| c.is_ascii_alphanumeric() || ".-_+".contains(c))
                || !agent.root.path(&format!("/boot/vmlinuz-{kernel}")).exists()
            {
                return Err(format!("{kernel} is not an installed kernel"));
            }
            Ok(one(
                &format!("Kernel {kernel}"),
                Some("system.initrd_missing"),
                step(
                    "initramfs",
                    &format!("Build the start-up file for {kernel}"),
                    "Takes a minute.".into(),
                    None,
                    Undo::None,
                    true,
                    format!("sudo update-initramfs -c -k {kernel}"),
                    Call::BuildInitramfs {
                        kernel: kernel.into(),
                    },
                ),
            ))
        })(),
        "system.set_graphical_target" => Ok(one(
            "systemd",
            Some("system.boots_to_text"),
            step(
                "target",
                "Start with the desktop from the next start",
                String::new(),
                None,
                Undo::Full,
                true,
                "sudo systemctl set-default graphical.target".into(),
                Call::SetDefaultTarget {
                    target: "graphical.target".into(),
                },
            ),
        )),
        "system.update_grub" => Ok(one(
            "GRUB",
            Some("system.grub_missing_kernel"),
            step(
                "grub",
                "Write the boot menu again from the kernels in /boot",
                String::new(),
                None,
                Undo::None,
                true,
                "sudo update-grub".into(),
                Call::UpdateGrub,
            ),
        )),
        "system.reset_environment" => Ok(one(
            "/etc/environment",
            Some("system.environment_file"),
            step(
                "environment",
                "Put back Ubuntu's PATH line",
                format!(
                    "Sets PATH=\"{}\", drops `export` words, and turns lines with $ into comments. A copy of the file is kept for the undo.",
                    fix::DEFAULT_PATH
                ),
                None,
                Undo::Full,
                true,
                "sudoedit /etc/environment".into(),
                Call::ResetEnvironmentPath,
            ),
        )),
        "system.fix_alternative" => (|| {
            let name = need(subject, "name")?;
            if !fix::is_plain_file_name(name)
                || !agent
                    .root
                    .path(&format!("/var/lib/dpkg/alternatives/{name}"))
                    .exists()
            {
                return Err(format!("{name} is not a system link"));
            }
            Ok(one(
                name,
                Some("system.alternative_broken"),
                step(
                    "alternative",
                    &format!("Point {name} to the best installed choice"),
                    String::new(),
                    None,
                    Undo::None,
                    true,
                    format!("sudo update-alternatives --auto {name}"),
                    Call::SetAlternativeAuto { name: name.into() },
                ),
            ))
        })(),
        "services.unmask" => (|| {
            let unit = need(subject, "unit")?;
            if !UNMASKABLE_UNITS.contains(&unit) {
                return Err(format!("{unit} is not a system part DeeCure unmasks"));
            }
            Ok(one(unit, Some("services.core_masked"), unmask_step(unit)))
        })(),
        "accounts.fix_home_owner" => Ok(one(
            "Your home folder",
            Some("accounts.home_root_owned"),
            step(
                "chown",
                "Give your home files back to you",
                "Only these paths, and what root owns inside them: ~, ~/.config, ~/.cache, ~/.local, ~/.Xauthority, ~/.ICEauthority, ~/.dbus. Links are never followed.".into(),
                None,
                Undo::None,
                true,
                "sudo chown -R $USER: ~/.config ~/.cache ~/.local   # only files root owns".into(),
                Call::FixHomeOwnership,
            ),
        )),
        "accounts.reset_shell" => Ok(one(
            "/etc/passwd",
            Some("accounts.shell_missing"),
            step(
                "shell",
                "Set your shell to /bin/bash",
                "Applies to new terminals and sign-ins.".into(),
                None,
                Undo::None,
                true,
                "sudo usermod -s /bin/bash $USER".into(),
                Call::ResetShell,
            ),
        )),
        "accounts.disable_sudoers_file" => (|| {
            let path = need(subject, "file")?;
            let Some(name) = path.strip_prefix("/etc/sudoers.d/") else {
                return Err(format!(
                    "{path} is not in /etc/sudoers.d; DeeCure never edits it. Run pkexec visudo to fix it"
                ));
            };
            if !fix::is_plain_file_name(name) || name.contains('.') {
                return Err(format!("'{name}' is not a sudoers file sudo reads"));
            }
            Ok(one(
                path,
                Some("accounts.sudoers_broken"),
                step(
                    "sudoers",
                    &format!("Turn off {name}"),
                    "sudo skips files with a dot in the name. Undo puts the name back.".into(),
                    None,
                    Undo::Full,
                    true,
                    format!("pkexec mv {path} {path}.disabled"),
                    Call::SetSudoersFile {
                        file: name.into(),
                        enabled: false,
                    },
                ),
            ))
        })(),
        "security.reset_permissions" => (|| {
            let path = need(subject, "path")?;
            let Some((_, mode, user, group)) = SYSTEM_MODES.iter().find(|m| m.0 == path) else {
                return Err(format!("{path} is not a path DeeCure resets"));
            };
            Ok(one(
                path,
                Some("security.system_permissions"),
                step(
                    "mode",
                    &format!("Set {path} to {mode:o}, {user}:{group}"),
                    "Only this path, never what is inside it.".into(),
                    None,
                    Undo::None,
                    true,
                    format!("sudo chown {user}:{group} {path} && sudo chmod {mode:o} {path}"),
                    Call::ResetPermissions { path: path.into() },
                ),
            ))
        })(),
        "network.start_network_manager" => {
            let unit = "NetworkManager.service";
            let mut steps = Vec::new();
            if masked(agent, unit) {
                steps.push(unmask_step(unit));
            }
            steps.push(step(
                "enable",
                "Start NetworkManager now and at every start",
                String::new(),
                None,
                Undo::None,
                true,
                format!("sudo systemctl enable --now {unit}"),
                Call::SetServiceEnabled {
                    unit: unit.into(),
                    enabled: true,
                },
            ));
            Ok(Repair {
                subtitle: unit.into(),
                rule: Some("network.manager_off"),
                steps,
            })
        }
        "network.reset_dns" => Ok(one(
            "/etc/resolv.conf",
            Some("network.dns_broken"),
            step(
                "resolv",
                "Point /etc/resolv.conf to systemd-resolved",
                "Ubuntu's default. The old file or link is kept for the undo.".into(),
                None,
                Undo::Full,
                true,
                "sudo ln -sf ../run/systemd/resolve/stub-resolv.conf /etc/resolv.conf".into(),
                Call::ResetResolvConf,
            ),
        )),
        "network.add_hosts_name" => Ok(one(
            "/etc/hosts",
            Some("network.hosts_name"),
            step(
                "hosts",
                "Add this computer's name to /etc/hosts",
                "Adds 127.0.1.1 and the host name, as Ubuntu does (and the localhost line if it is missing). A copy is kept for the undo.".into(),
                None,
                Undo::Full,
                true,
                "echo \"127.0.1.1 $(hostname)\" | sudo tee -a /etc/hosts".into(),
                Call::AddHostsName,
            ),
        )),
        _ => return None,
    };
    Some(r)
}

fn restore_step(packages: Vec<String>) -> Step {
    let list = packages.join(" ");
    step(
        "restore",
        &format!("Put back {list}"),
        "Installs Ubuntu's own version again. --no-remove: apt stops instead of removing anything."
            .into(),
        None,
        Undo::None,
        true,
        format!("sudo apt-get install --reinstall --no-remove {list}"),
        Call::RestorePackages { packages },
    )
}

async fn restore(subject: Option<&str>) -> Result<Repair, String> {
    let package = need(subject, "package")?;
    if !fix::is_package_name(package) {
        return Err(format!("'{package}' is not a package name"));
    }
    if !RESTORABLE_PACKAGES.contains(&package) && !required(package).await {
        return Err(format!(
            "{package} is not a core package DeeCure puts back; install it with sudo apt install {package}"
        ));
    }
    let packages = if package == "python3" {
        vec!["python3".into(), "python3-minimal".into()]
    } else {
        vec![package.to_owned()]
    };
    Ok(Repair {
        subtitle: "From Ubuntu's archive".into(),
        rule: None,
        steps: vec![restore_step(packages)],
    })
}

async fn fix_dependencies() -> Result<Step, String> {
    let sim = command::output_any("apt-get", &["-s", "-f", "install"], LIMIT)
        .await
        .unwrap_or_default();
    let removals = simulated_removals(&sim);
    if let Some(p) = removals.iter().find(|p| NEVER_REMOVE.contains(&p.as_str())) {
        return Err(format!(
            "apt would remove {p}, which the system needs, so DeeCure does not run it. Run sudo apt-get -f install in a terminal and read what it plans"
        ));
    }
    let description = if removals.is_empty() {
        "apt installs or replaces what the broken packages need.".to_owned()
    } else {
        format!("apt also removes: {}.", removals.join(", "))
    };
    Ok(step(
        "fix-broken",
        "Repair broken dependencies",
        description,
        None,
        Undo::None,
        true,
        "sudo apt-get -f install".into(),
        Call::FixBrokenDependencies,
    ))
}

async fn flatpak_runtime(subject: Option<&str>) -> Result<Repair, String> {
    let runtime = need(subject, "runtime")?;
    if !fix::is_flatpak_ref(runtime) {
        return Err(format!("'{runtime}' is not a Flatpak runtime"));
    }
    // Install it where the app that needs it is: the user's own installation needs no password.
    let apps = command::output(
        "flatpak",
        &["list", "--app", "--columns=runtime,installation"],
        LIMIT,
    )
    .await
    .unwrap_or_default();
    let system = !apps.lines().any(|l| {
        let mut f = l.split('\t');
        f.next() == Some(runtime) && f.next().map(str::trim) == Some("user")
    });
    let flag = if system { "--system" } else { "--user" };
    let sudo = if system { "sudo " } else { "" };
    Ok(Repair {
        subtitle: format!("Flatpak ({})", if system { "system" } else { "your apps" }),
        rule: Some("packages.flatpak_runtime_missing"),
        steps: vec![step(
            "flatpak",
            &format!("Install {runtime}"),
            "From the Flatpak remote the app came from.".into(),
            None,
            Undo::None,
            true,
            format!("{sudo}flatpak install {flag} -y {runtime}"),
            Call::InstallFlatpakRuntime {
                runtime: runtime.into(),
                system,
            },
        )],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_apt_would_remove() {
        assert_eq!(
            simulated_removals(
                "Reading...\nRemv foo:amd64 [1.0]\nInst bar (2.0 Ubuntu:24.04)\nRemv gdm3 [46]\n"
            ),
            ["foo", "gdm3"]
        );
    }
}
