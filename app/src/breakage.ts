// SPDX-License-Identifier: Apache-2.0
// The system-breakage checks (docs/01-product/system-breakage/README.md): software removed,
// replaced, or set up wrong. Overview › System Check shows them by area; each warning also
// shows the change recorded just before it started.

import type { HistoryEvent } from "./api";

export interface BreakageArea {
  id: string;
  label: string;
  /** What the area covers, in a few words. */
  covers: string;
  /** Rule IDs in this area. */
  rules: string[];
}

export const BREAKAGE_AREAS: BreakageArea[] = [
  {
    id: "core",
    label: "Core packages",
    covers: "System Python, the desktop, sudo, NetworkManager, core libraries",
    rules: [
      "packages.python_missing",
      "packages.python_swapped",
      "packages.local_python",
      "packages.desktop_removed",
      "packages.core_removed",
      "packages.core_foreign",
      "packages.required_missing",
    ],
  },
  {
    id: "apt",
    label: "Package system",
    covers: "Dependencies, software sources, keys, holds, pip",
    rules: [
      "packages.broken",
      "packages.broken_dependencies",
      "packages.source_error",
      "packages.source_other_release",
      "packages.source_key",
      "packages.lists_old",
      "packages.held_security",
      "packages.pip_system",
      "packages.upgrade_stopped",
    ],
  },
  {
    id: "boot",
    label: "Start-up",
    covers: "/etc/fstab, kernel start-up files, drivers, masked parts, boot menu",
    rules: [
      "storage.fstab_error",
      "system.initrd_missing",
      "system.dkms_next_kernel",
      "system.boots_to_text",
      "system.grub_missing_kernel",
      "services.core_masked",
      "storage.boot_low",
    ],
  },
  {
    id: "signin",
    label: "Sign-in and desktop",
    covers: "Home files owned by root, shell, PATH, sign-in files, crashes",
    rules: [
      "accounts.home_root_owned",
      "accounts.shell_missing",
      "accounts.path_broken",
      "system.environment_file",
      "accounts.login_file_error",
      "system.desktop_crashing",
      "services.login_screen_failed",
    ],
  },
  {
    id: "admin",
    label: "Admin rights",
    covers: "sudoers, sudo's permission, admin accounts",
    rules: ["accounts.sudoers_broken", "accounts.sudo_broken", "accounts.no_admin", "accounts.lost_admin", "accounts.extra_root"],
  },
  {
    id: "files",
    label: "System files",
    covers: "Permissions, copies in /usr/local, ld.so.preload, system links, changed files",
    rules: [
      "security.system_permissions",
      "system.local_shadow",
      "system.local_library",
      "security.ld_preload",
      "system.alternative_broken",
      "security.core_files_changed",
    ],
  },
  {
    id: "network",
    label: "Network set-up",
    covers: "NetworkManager, DNS, /etc/hosts, netplan",
    rules: ["network.manager_off", "network.dns_broken", "network.hosts_name", "network.netplan_error"],
  },
  {
    id: "release",
    label: "Release and kernel",
    covers: "Support end, the running kernel's files, a spare kernel, restart needed",
    rules: ["system.release_eol", "system.kernel_files_removed", "system.no_spare_kernel", "system.reboot_required"],
  },
  {
    id: "apps",
    label: "Snap and Flatpak",
    covers: "snapd, base snaps, snap changes, Flatpak runtimes",
    rules: ["packages.snapd_off", "packages.snap_base_missing", "packages.snap_changes_failing", "packages.flatpak_runtime_missing"],
  },
];

const ALL = new Set(BREAKAGE_AREAS.flatMap((a) => a.rules));

/** True for a rule of this catalog: its warning shows the change just before it started. */
export function isBreakageRule(rule: string): boolean {
  return ALL.has(rule);
}

/** How far back "just before" looks. */
export const JUST_BEFORE_MS = 60 * 60_000;

/**
 * The changes in the hour before a problem was first seen (it is checked every 15 minutes, so a
 * change up to 15 minutes after the first failed check can still be the cause), newest first.
 */
export function changesBefore(events: HistoryEvent[], firstSeen: number): HistoryEvent[] {
  return events
    .filter((e) => e.at >= firstSeen - JUST_BEFORE_MS && e.at <= firstSeen + 15 * 60_000)
    .sort((a, b) => b.at - a.at);
}

/** "12 minutes before", "3 minutes after", "just before". */
export function gapWords(at: number, firstSeen: number): string {
  const minutes = Math.round(Math.abs(firstSeen - at) / 60_000);
  if (minutes < 1) return "just before";
  const unit = minutes === 1 ? "minute" : "minutes";
  return at <= firstSeen ? `${minutes} ${unit} before` : `${minutes} ${unit} after the check`;
}
