// SPDX-License-Identifier: Apache-2.0

//! Admin read-outs: things only root may read. Each returns JSON or text, never secrets:
//! password hashes stay in /etc/shadow, only their status is reported, and BIOS passwords
//! are never read, only whether one is set.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

/// One account's password status, from `/etc/shadow` (the hash itself is never returned).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountStatus {
    pub user: String,
    /// True when the password is locked (`!` or `*`).
    pub locked: bool,
    /// True when there is no password at all (an empty field).
    pub empty: bool,
    /// Days since 1970 when the password last changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_day: Option<u64>,
    /// Days a password may be kept, when set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_days: Option<u64>,
}

/// Reads `/etc/shadow` lines for the given users.
pub fn shadow_status(shadow: &str, users: &[String]) -> Vec<AccountStatus> {
    shadow
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let user = (*f.first()?).to_owned();
            if !users.contains(&user) {
                return None;
            }
            let hash = f.get(1).copied().unwrap_or("");
            Some(AccountStatus {
                locked: hash.starts_with('!') || hash.starts_with('*'),
                empty: hash.is_empty(),
                changed_day: f.get(2).and_then(|v| v.parse().ok()),
                max_days: f
                    .get(4)
                    .and_then(|v| v.parse().ok())
                    .filter(|d| *d < 99_999),
                user,
            })
        })
        .collect()
}

/// Human users (UID 0 and 1000-59999) from `/etc/passwd`.
pub fn human_users(passwd: &str) -> Vec<String> {
    passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let uid: u32 = f.get(2)?.parse().ok()?;
            let name = (*f.first()?).to_owned();
            (uid == 0 || (1000..60_000).contains(&uid)).then_some(name)
        })
        .collect()
}

/// Each user's crontab from `/var/spool/cron/crontabs`.
pub fn all_crontabs(dir: &std::path::Path) -> BTreeMap<String, String> {
    std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().is_file())
                .filter_map(|e| {
                    Some((
                        e.file_name().to_string_lossy().into_owned(),
                        std::fs::read_to_string(e.path()).ok()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Disk names `smartctl` may read: `sda`, `nvme0n1`, `mmcblk0`, and nothing else.
pub fn is_disk(name: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if let Some(rest) = name.strip_prefix("sd") {
        return (1..=3).contains(&rest.len()) && rest.chars().all(|c| c.is_ascii_lowercase());
    }
    if let Some(rest) = name.strip_prefix("nvme") {
        return rest
            .split_once('n')
            .is_some_and(|(a, b)| digits(a) && digits(b));
    }
    name.strip_prefix("mmcblk").is_some_and(digits)
}

/// `dmidecode -t 16 -t 17`: the board's memory arrays (most memory, slots, error correction)
/// and every slot, with the rated speed next to the one it runs at and its bank (channel).
pub fn memory_slots(text: &str) -> Value {
    let array_keys = [
        "Use",
        "Location",
        "Maximum Capacity",
        "Number Of Devices",
        "Error Correction Type",
    ];
    let module_keys = [
        "Size",
        "Type",
        "Speed",
        "Configured Memory Speed",
        "Form Factor",
        "Manufacturer",
        "Locator",
        "Bank Locator",
        "Part Number",
        "Rank",
        "Data Width",
        "Total Width",
    ];
    let fields = |block: &str, keys: &[&str]| -> BTreeMap<String, String> {
        block
            .lines()
            .filter_map(|l| l.trim().split_once(": "))
            .filter(|(k, _)| keys.contains(k))
            .map(|(k, v)| (k.to_owned(), v.trim().to_owned()))
            .collect()
    };
    let mut arrays = Vec::new();
    let mut modules = Vec::new();
    for block in text.split("\n\n") {
        let title = block.lines().nth(1).unwrap_or("").trim();
        if title == "Physical Memory Array" {
            let a = fields(block, &array_keys);
            // Arrays for video or cache memory are not the RAM a person can add to.
            if a.get("Use").is_none_or(|u| u == "System Memory") {
                arrays.push(a);
            }
        } else if title == "Memory Device" {
            let mut m = fields(block, &module_keys);
            m.insert(
                "Filled".into(),
                (!m.get("Size").is_some_and(|s| s.starts_with("No Module"))).to_string(),
            );
            modules.push(m);
        }
    }
    json!({ "arrays": arrays, "modules": modules })
}

/// The board's slots and sockets from `dmidecode -t 8 -t 9`: each port connector (USB, HDMI,
/// audio, and so on) and each expansion slot (PCIe, M.2) with whether it is in use. The maker
/// writes this table, so on some computers it is missing or not complete.
pub fn slots_and_ports(text: &str) -> Value {
    let port_keys = [
        "Internal Reference Designator",
        "Internal Connector Type",
        "External Reference Designator",
        "External Connector Type",
        "Port Type",
    ];
    let slot_keys = [
        "Designation",
        "Type",
        "Current Usage",
        "Length",
        "Bus Address",
    ];
    let fields = |block: &str, keys: &[&str]| -> BTreeMap<String, String> {
        block
            .lines()
            .filter_map(|l| l.trim().split_once(": "))
            .filter(|(k, _)| keys.contains(k))
            .map(|(k, v)| (k.to_owned(), v.trim().to_owned()))
            .collect()
    };
    let mut ports = Vec::new();
    let mut slots = Vec::new();
    for block in text.split("\n\n") {
        match block.lines().nth(1).unwrap_or("").trim() {
            "Port Connector Information" => ports.push(fields(block, &port_keys)),
            "System Slot Information" => slots.push(fields(block, &slot_keys)),
            _ => {}
        }
    }
    json!({ "ports": ports, "slots": slots })
}

/// A BIOS settings interface (`/sys/class/firmware-attributes/<name>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BiosInterface {
    pub name: String,
    /// Whether a BIOS admin password is set (`authentication/Admin/is_enabled`); changing
    /// settings from Linux needs it when it is. `None` when the interface does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin_password: Option<bool>,
    /// The same for the power-on (system) password.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_password: Option<bool>,
    pub settings: Vec<BiosSetting>,
}

/// One BIOS setting with its value now and what it may be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BiosSetting {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// `enumeration`, `integer`, `string`, or another type the firmware names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
}

/// Names the firmware gives its folders: letters, digits, `_.-`, never a path.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

/// One short line from a sysfs file, or nothing (missing, unreadable, or too long).
fn short(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.trim_end_matches('\n');
    (!line.is_empty() && line.len() <= 512 && !line.contains('\n')).then(|| line.to_owned())
}

/// Every BIOS setting under `<root>/sys/class/firmware-attributes` (Dell, Lenovo, HP), with
/// whether the BIOS admin and power-on passwords are set. Password files are never read.
pub fn bios_settings(root: &Path) -> Vec<BiosInterface> {
    let names = |dir: &Path| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| plain_name(n))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    };
    let base = root.join("sys/class/firmware-attributes");
    names(&base)
        .into_iter()
        .map(|name| {
            let dir = base.join(&name);
            let password = |role: &str| {
                short(&dir.join("authentication").join(role).join("is_enabled")).map(|v| v == "1")
            };
            let settings = names(&dir.join("attributes"))
                .into_iter()
                .filter(|n| dir.join("attributes").join(n).is_dir())
                .map(|n| {
                    let a = dir.join("attributes").join(&n);
                    let file = |f: &str| short(&a.join(f));
                    let kind = file("type");
                    BiosSetting {
                        label: file("display_name").filter(|l| *l != n),
                        value: file("current_value"),
                        default: file("default_value"),
                        options: file("possible_values")
                            .map(|v| {
                                v.split(';')
                                    .filter(|o| !o.is_empty())
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default(),
                        min: file("min_value").or_else(|| file("min_length")),
                        max: file("max_value").or_else(|| file("max_length")),
                        name: n,
                        kind,
                    }
                })
                .collect();
            BiosInterface {
                admin_password: password("Admin"),
                system_password: password("System"),
                settings,
                name,
            }
        })
        .collect()
}

/// The NVMe controller of a disk name such as `nvme0n1` (`nvme0`), checked by [`is_disk`].
pub fn nvme_controller(disk: &str) -> Option<String> {
    if !is_disk(disk) || !disk.starts_with("nvme") {
        return None;
    }
    disk.rsplit_once('n')
        .map(|(c, _)| c.to_owned())
        .filter(|c| c.len() > 4)
}

fn le(bytes: &[u8], at: usize, len: usize) -> Option<u64> {
    let b = bytes.get(at..at + len)?;
    Some(b.iter().rev().fold(0, |n, &x| (n << 8) | u64::from(x)))
}

fn ascii(bytes: &[u8], at: usize, len: usize) -> Option<String> {
    let b = bytes.get(at..at + len)?;
    let s: String = b
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| {
            if c.is_ascii_graphic() || c == b' ' {
                c as char
            } else {
                '?'
            }
        })
        .collect();
    Some(s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// The parts of NVMe "Identify Controller" (`nvme id-ctrl -o binary`, 4096 bytes, offsets from
/// the NVMe base specification) a person can use. The serial number is left out.
pub fn nvme_identify_controller(b: &[u8]) -> Option<Value> {
    if b.len() < 4096 {
        return None;
    }
    let kelvin = |at| le(b, at, 2).filter(|k| *k > 0).map(|k| k as i64 - 273);
    let frmw = b[260];
    Some(json!({
        "model": ascii(b, 24, 40),
        "firmware": ascii(b, 64, 8),
        "firmware_slots": (frmw >> 1) & 0x7,
        "slot1_read_only": frmw & 1 == 1,
        "activate_without_reset": frmw & 0x10 != 0,
        "power_states": u64::from(b[263]) + 1,
        "autonomous_power_saving": b[265] & 1 == 1,
        "warning_celsius": kelvin(266),
        "critical_celsius": kelvin(268),
        "namespaces": le(b, 516, 4),
        "write_cache": b[525] & 1 == 1,
        "self_test": le(b, 256, 2).map(|oacs| oacs & 0x10 != 0),
    }))
}

/// Relative performance of an NVMe block format (`RP` field).
const PERFORMANCE: [&str; 4] = ["best", "better", "good", "degraded"];

/// NVMe "Identify Namespace" (`nvme id-ns -o binary`): its size and every block format it
/// offers, with the one in use. A drive that offers 4096-byte blocks is a bit faster with them.
pub fn nvme_identify_namespace(b: &[u8]) -> Option<Value> {
    if b.len() < 4096 {
        return None;
    }
    let count = usize::from(b[25]) + 1;
    let flbas = b[26];
    let in_use = usize::from(flbas & 0xF) | (usize::from(flbas >> 5 & 0x3) << 4);
    let formats: Vec<Value> = (0..count.min(64))
        .filter_map(|i| {
            let f = le(b, 128 + 4 * i, 4)?;
            let shift = (f >> 16) & 0xFF;
            (9..=16).contains(&shift).then(|| {
                json!({
                    "block_size": 1u64 << shift,
                    "metadata": f & 0xFFFF,
                    "performance": PERFORMANCE[((f >> 24) & 3) as usize],
                    "in_use": i == in_use,
                })
            })
        })
        .collect();
    let block = formats
        .iter()
        .find(|f| f["in_use"] == true)
        .and_then(|f| f["block_size"].as_u64());
    Some(json!({
        "blocks": le(b, 0, 8),
        "size_bytes": block.and_then(|s| le(b, 0, 8)?.checked_mul(s)),
        "formats": formats,
    }))
}

/// NVMe "Firmware Slot Information" (`nvme fw-log -o binary`, 512 bytes): the version in each
/// slot, the active slot, and the one the next reset starts.
pub fn nvme_firmware_log(b: &[u8]) -> Option<Value> {
    if b.len() < 64 {
        return None;
    }
    let slots: Vec<Value> = (1..=7)
        .filter_map(|n| ascii(b, 8 * n, 8).map(|v| json!({ "slot": n, "version": v })))
        .collect();
    let next = (b[0] >> 4) & 0x7;
    Some(json!({
        "active": b[0] & 0x7,
        "next": (next != 0).then_some(next),
        "slots": slots,
    }))
}

/// The drive's self-test log from `smartctl -j -l selftest` (ATA and NVMe, newest first),
/// and the test running now, if any.
pub fn self_tests(json: &str) -> Value {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let text = |v: &Value| v.get("string").and_then(Value::as_str).map(str::to_owned);
    let mut tests = Vec::new();
    if let Some(table) = v
        .pointer("/ata_smart_self_test_log/standard/table")
        .and_then(Value::as_array)
    {
        for t in table {
            tests.push(json!({
                "kind": t.get("type").and_then(text),
                "result": t.get("status").and_then(text),
                "passed": t.pointer("/status/passed").and_then(Value::as_bool),
                "hours": t.get("lifetime_hours").and_then(Value::as_u64),
            }));
        }
    }
    if let Some(table) = v
        .pointer("/nvme_self_test_log/table")
        .and_then(Value::as_array)
    {
        for t in table {
            let result = t.pointer("/self_test_result/value").and_then(Value::as_u64);
            tests.push(json!({
                "kind": t.get("self_test_code").and_then(text),
                "result": t.get("self_test_result").and_then(text),
                "passed": result.map(|r| r == 0),
                "hours": t.get("power_on_hours").and_then(Value::as_u64),
            }));
        }
    }
    let running = v
        .pointer("/nvme_self_test_log/current_self_test_operation")
        .or_else(|| v.pointer("/ata_smart_data/self_test/status"))
        .and_then(text)
        .filter(|s| {
            let s = s.to_ascii_lowercase();
            !s.contains("no self-test") && !s.contains("completed") && !s.contains("never")
        });
    let logged =
        v.get("ata_smart_self_test_log").is_some() || v.get("nvme_self_test_log").is_some();
    json!({ "supported": logged, "running": running, "tests": tests })
}

/// A drive's wear and failure signs from `smartctl -j -a`, for the background health file.
/// Every field is there for every drive (0 where it does not apply), so a rule never waits
/// on a value an NVMe or SATA drive cannot have.
pub fn drive_health(name: &str, json: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(json).ok()?;
    let nvme = v.get("nvme_smart_health_information_log");
    let raw = |id: u64| {
        v.pointer("/ata_smart_attributes/table")?
            .as_array()?
            .iter()
            .find(|a| a.get("id").and_then(Value::as_u64) == Some(id))?
            .pointer("/raw/value")?
            .as_u64()
    };
    let passed = v.pointer("/smart_status/passed").and_then(Value::as_bool);
    if nvme.is_none() && passed.is_none() {
        return None;
    }
    let field = |k: &str| {
        nvme.and_then(|n| n.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    Some(json!({
        "name": name,
        "model": v.get("model_name").and_then(Value::as_str),
        "life_used": field("percentage_used"),
        "critical_warning": field("critical_warning"),
        "media_errors": field("media_errors"),
        "reallocated": raw(5).unwrap_or(0),
        "pending": raw(197).unwrap_or(0),
        "failed": passed == Some(false),
    }))
}

/// One rule from the sudo settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SudoRule {
    /// The file, such as `/etc/sudoers.d/90-cloud-init-users`.
    pub file: String,
    /// The whole rule, as written (comments removed, continued lines joined).
    pub line: String,
    /// Who it is for (`%sudo` is a group), or `Defaults`, or an alias kind.
    pub who: String,
    /// True when it lets someone run commands without their password.
    pub no_password: bool,
    /// True when it allows every command.
    pub all_commands: bool,
}

/// A sudoers line without its comment. `#` followed by a digit is a user ID (`#1000`), not
/// a comment.
fn strip_comment(line: &str) -> &str {
    let b = line.as_bytes();
    let at = (0..b.len()).find(|&i| b[i] == b'#' && !b.get(i + 1).is_some_and(u8::is_ascii_digit));
    at.map_or(line, |i| &line[..i]).trim()
}

/// The rules in one sudoers file. `#include` lines are kept as rules of their own.
pub fn sudo_rules(file: &str, text: &str) -> Vec<SudoRule> {
    let mut joined = Vec::new();
    let mut current = String::new();
    for raw in text.lines() {
        let l = raw.trim();
        let is_include = l.starts_with("#include") || l.starts_with("@include");
        let l = if is_include { l } else { strip_comment(l) };
        if let Some(part) = l.strip_suffix('\\') {
            current.push_str(part.trim());
            current.push(' ');
            continue;
        }
        current.push_str(l);
        let line = std::mem::take(&mut current).trim().to_owned();
        if !line.is_empty() {
            joined.push(line);
        }
    }
    joined
        .into_iter()
        .map(|line| {
            let who = line.split_whitespace().next().unwrap_or("").to_owned();
            let commands = line.split_once('=').map_or("", |(_, c)| c);
            SudoRule {
                no_password: commands.contains("NOPASSWD:"),
                all_commands: !who.starts_with("Defaults")
                    && commands
                        .rsplit(':')
                        .next()
                        .unwrap_or("")
                        .split(',')
                        .any(|c| c.split_whitespace().last() == Some("ALL")),
                file: file.to_owned(),
                line,
                who,
            }
        })
        .collect()
}

/// Files sudo reads from `/etc/sudoers.d`: names without `.` and not ending in `~`.
pub fn sudoers_d_names(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = names
        .filter(|n| !n.contains('.') && !n.ends_with('~') && plain_name(n))
        .collect();
    v.sort();
    v
}

/// `sshd -T` output: `key value` lines, keys that repeat (such as `listenaddress`) joined.
pub fn sshd_settings(text: &str) -> BTreeMap<String, String> {
    let mut m: BTreeMap<String, String> = BTreeMap::new();
    for l in text.lines() {
        let Some((k, v)) = l.trim().split_once(' ') else {
            continue;
        };
        m.entry(k.to_ascii_lowercase())
            .and_modify(|old| {
                old.push_str(", ");
                old.push_str(v.trim());
            })
            .or_insert_with(|| v.trim().to_owned());
    }
    m
}

/// A weak SSH server setting: (level, what is weak).
pub fn sshd_weak(s: &BTreeMap<String, String>) -> Vec<(&'static str, String)> {
    let is = |k: &str, v: &str| s.get(k).is_some_and(|x| x == v);
    let passwords = is("passwordauthentication", "yes")
        || (is("kbdinteractiveauthentication", "yes") && is("usepam", "yes"));
    let mut out = Vec::new();
    if is("permitemptypasswords", "yes") {
        out.push((
            "critical",
            "Accounts without a password can sign in".to_owned(),
        ));
    }
    if is("permitrootlogin", "yes") && passwords {
        out.push(("warning", "root can sign in with a password".to_owned()));
    }
    if passwords {
        out.push((
            "info",
            "Passwords are accepted; keys are much safer".to_owned(),
        ));
    }
    if s.get("maxauthtries")
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n > 6)
    {
        out.push((
            "info",
            "More than 6 password tries per connection".to_owned(),
        ));
    }
    if is("x11forwarding", "yes") {
        out.push(("info", "Graphical apps can be forwarded (X11)".to_owned()));
    }
    let old = |k: &str, bad: &[&str]| {
        s.get(k).and_then(|v| {
            let found: Vec<&str> = v
                .split(',')
                .map(str::trim)
                .filter(|a| bad.iter().any(|b| a.contains(b)))
                .collect();
            (!found.is_empty()).then(|| found.join(", "))
        })
    };
    if let Some(c) = old("ciphers", &["-cbc", "3des", "arcfour"]) {
        out.push(("warning", format!("Old ciphers allowed: {c}")));
    }
    if let Some(c) = old("macs", &["md5", "-96", "hmac-sha1"]) {
        out.push(("info", format!("Old message checks allowed: {c}")));
    }
    if let Some(c) = old(
        "kexalgorithms",
        &["group1-sha1", "group14-sha1", "group-exchange-sha1"],
    ) {
        out.push(("info", format!("Old key exchanges allowed: {c}")));
    }
    out
}

/// The first error lines of `visudo -c`, or `None` when every sudoers file reads fine.
/// Only the messages: never the rules themselves.
pub fn sudoers_errors(ok: bool, text: &str) -> Option<Vec<String>> {
    if ok {
        return None;
    }
    let lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.ends_with(": parsed OK"))
        .take(5)
        .map(str::to_owned)
        .collect();
    Some(if lines.is_empty() {
        vec!["visudo -c failed".into()]
    } else {
        lines
    })
}

/// `(accounts in the sudo or admin group that have a password, root is locked)`, from
/// `/etc/group`, `/etc/passwd`, and `/etc/shadow`. Only the two sums leave the helper.
pub fn admins(group: &str, passwd: &str, shadow: &str) -> (usize, bool) {
    let mut members: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut gids = Vec::new();
    for line in group.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 4 && (f[0] == "sudo" || f[0] == "admin") {
            gids.push(f[2].to_owned());
            members.extend(f[3].split(',').filter(|m| !m.is_empty()).map(str::to_owned));
        }
    }
    for line in passwd.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 4 && gids.iter().any(|g| g == f[3]) {
            members.insert(f[0].to_owned());
        }
    }
    let mut with_password = 0;
    let mut root_locked = true;
    for line in shadow.lines() {
        let f: Vec<&str> = line.split(':').collect();
        let (Some(name), Some(hash)) = (f.first(), f.get(1)) else {
            continue;
        };
        let usable = !hash.is_empty() && !hash.starts_with(['!', '*']);
        if *name == "root" {
            root_locked = !usable;
        }
        if usable && members.contains(*name) {
            with_password += 1;
        }
    }
    (with_password, root_locked)
}

/// Kernel files `grub.cfg` names (`linux /boot/vmlinuz-...`), as paths from the root of the
/// filesystem: a separate `/boot` disk names them without `/boot`.
pub fn grub_kernels(cfg: &str) -> Vec<String> {
    let mut out: Vec<String> = cfg
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            (f.next()? == "linux").then(|| f.next()).flatten()
        })
        .filter(|p| p.starts_with('/') && !p.contains('$'))
        .map(|p| {
            if p.starts_with("/boot/") {
                p.to_owned()
            } else {
                format!("/boot{p}")
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_reads_for_the_breakage_checks() {
        assert_eq!(sudoers_errors(true, "/etc/sudoers: parsed OK\n"), None);
        assert_eq!(
            sudoers_errors(
                false,
                "/etc/sudoers: parsed OK\n/etc/sudoers.d/bad:1:5: syntax error\n"
            ),
            Some(vec!["/etc/sudoers.d/bad:1:5: syntax error".to_owned()])
        );
        assert_eq!(
            admins(
                "sudo:x:27:kk,old\nadmin:x:120:\n",
                "root:x:0:0::/root:/bin/bash\nkk:x:1000:1000::/home/kk:/bin/bash\n",
                "root:!:1::::::\nkk:$y$abc:1::::::\nold:!$y$x:1::::::\n"
            ),
            (1, true)
        );
        assert_eq!(admins("sudo:x:27:\n", "", "root:*:1::::::\n"), (0, true));
        assert_eq!(
            grub_kernels(
                "menuentry 'Ubuntu' {\n\tlinux\t/boot/vmlinuz-6.8.0-47-generic root=UUID=x ro\n\tlinux /vmlinuz-6.8.0-45-generic ro\n\tlinux $kernel\n"
            ),
            [
                "/boot/vmlinuz-6.8.0-45-generic",
                "/boot/vmlinuz-6.8.0-47-generic"
            ]
        );
    }

    #[test]
    fn reports_password_status_without_hashes() {
        let shadow = "root:!:19800:0:99999:7:::\nriya:$y$j9T$abc$def:19850:0:90:7:::\nguest::19000:0:99999:7:::\ndaemon:*:19000:0:99999:7:::\n";
        let users = human_users(
            "root:x:0:0::/root:/bin/bash\ndaemon:x:1:1::/:/usr/sbin/nologin\nriya:x:1000:1000::/home/riya:/bin/bash\nguest:x:1001:1001::/home/guest:/bin/bash\n",
        );
        let s = shadow_status(shadow, &users);
        assert_eq!(s.len(), 3);
        assert!(s[0].locked);
        assert_eq!(
            (s[1].locked, s[1].max_days, s[1].changed_day),
            (false, Some(90), Some(19850))
        );
        assert!(s[2].empty);
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("$y$"), "hashes never leave the helper");
    }

    #[test]
    fn accepts_only_disk_names() {
        for good in ["sda", "nvme0n1", "mmcblk0", "sdab"] {
            assert!(is_disk(good), "{good}");
        }
        for bad in [
            "sda1",
            "../sda",
            "nvme0",
            "loop0",
            "dm-0",
            "sd",
            "nvme0n1p2",
        ] {
            assert!(!is_disk(bad), "{bad}");
        }
    }

    #[test]
    fn reads_memory_slots_and_board_limits() {
        let text = "Handle 0x0010, DMI type 16, 23 bytes\nPhysical Memory Array\n\tLocation: System Board Or Motherboard\n\tUse: System Memory\n\tError Correction Type: None\n\tMaximum Capacity: 64 GB\n\tNumber Of Devices: 2\n\nHandle 0x0011, DMI type 16, 23 bytes\nPhysical Memory Array\n\tUse: Video Memory\n\tMaximum Capacity: 1 GB\n\nHandle 0x0012, DMI type 17, 92 bytes\nMemory Device\n\tSize: 16 GB\n\tForm Factor: SODIMM\n\tLocator: DIMM A\n\tBank Locator: P0 CHANNEL A\n\tType: DDR5\n\tSpeed: 5600 MT/s\n\tConfigured Memory Speed: 4800 MT/s\n\tRank: 1\n\nHandle 0x0013, DMI type 17, 92 bytes\nMemory Device\n\tSize: No Module Installed\n\tLocator: DIMM B\n\tBank Locator: P0 CHANNEL B\n";
        let v = memory_slots(text);
        assert_eq!(
            v["arrays"].as_array().unwrap().len(),
            1,
            "video memory is left out"
        );
        assert_eq!(v["arrays"][0]["Maximum Capacity"], "64 GB");
        assert_eq!(v["modules"][0]["Configured Memory Speed"], "4800 MT/s");
        assert_eq!(v["modules"][0]["Bank Locator"], "P0 CHANNEL A");
        assert_eq!(v["modules"][1]["Filled"], "false");
    }

    #[test]
    fn reads_slots_and_ports() {
        let text = "# dmidecode 3.5\nGetting SMBIOS data from sysfs.\n\nHandle 0x0008, DMI type 8, 9 bytes\nPort Connector Information\n\tInternal Reference Designator: J3A1\n\tInternal Connector Type: None\n\tExternal Reference Designator: USB 1\n\tExternal Connector Type: Access Bus (USB)\n\tPort Type: USB\n\nHandle 0x0009, DMI type 8, 9 bytes\nPort Connector Information\n\tInternal Reference Designator: J9A1\n\tInternal Connector Type: None\n\tExternal Reference Designator: HDMI\n\tExternal Connector Type: Other\n\tPort Type: Video Port\n\nHandle 0x0020, DMI type 9, 17 bytes\nSystem Slot Information\n\tDesignation: M.2 SSD 1\n\tType: x4 PCI Express 4 x4\n\tCurrent Usage: In Use\n\tLength: Other\n\tID: 1\n\tCharacteristics:\n\t\t3.3 V is provided\n\tBus Address: 0000:02:00.0\n\nHandle 0x0021, DMI type 9, 17 bytes\nSystem Slot Information\n\tDesignation: M.2 SSD 2\n\tType: x4 PCI Express 4 x4\n\tCurrent Usage: Available\n\tLength: Other\n";
        let v = slots_and_ports(text);
        assert_eq!(v["ports"].as_array().unwrap().len(), 2);
        assert_eq!(v["ports"][1]["External Reference Designator"], "HDMI");
        assert_eq!(v["ports"][0]["Port Type"], "USB");
        assert_eq!(v["slots"][0]["Current Usage"], "In Use");
        assert_eq!(v["slots"][0]["Bus Address"], "0000:02:00.0");
        assert_eq!(v["slots"][1]["Designation"], "M.2 SSD 2");
        assert!(v["slots"][1].get("Bus Address").is_none());
        // A computer whose maker wrote neither table.
        assert_eq!(
            slots_and_ports("# dmidecode 3.5\n"),
            json!({ "ports": [], "slots": [] })
        );
    }

    #[test]
    fn reads_bios_settings_but_never_passwords() {
        let dir = std::env::temp_dir().join(format!("deecure-bios-{}", std::process::id()));
        let base = dir.join("sys/class/firmware-attributes/dell-wmi-sysman");
        let write = |p: &str, v: &str| {
            let p = base.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v).unwrap();
        };
        write("attributes/WakeOnLan/type", "enumeration\n");
        write("attributes/WakeOnLan/display_name", "Wake on LAN\n");
        write("attributes/WakeOnLan/current_value", "Disabled\n");
        write(
            "attributes/WakeOnLan/possible_values",
            "Disabled;LanOnly;\n",
        );
        write("attributes/PrimaryBattChargeCfg/type", "integer\n");
        write("attributes/PrimaryBattChargeCfg/current_value", "80\n");
        write("attributes/PrimaryBattChargeCfg/min_value", "50\n");
        write("attributes/PrimaryBattChargeCfg/max_value", "100\n");
        write("authentication/Admin/is_enabled", "1\n");
        write("authentication/Admin/current_password", "secret\n");
        write("authentication/System/is_enabled", "0\n");
        let v = bios_settings(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(
            (v[0].admin_password, v[0].system_password),
            (Some(true), Some(false))
        );
        let charge = &v[0].settings[0];
        assert_eq!(
            (
                charge.name.as_str(),
                charge.value.as_deref(),
                charge.min.as_deref(),
                charge.max.as_deref()
            ),
            ("PrimaryBattChargeCfg", Some("80"), Some("50"), Some("100"))
        );
        let wake = &v[0].settings[1];
        assert_eq!(wake.options, ["Disabled", "LanOnly"]);
        assert_eq!(wake.label.as_deref(), Some("Wake on LAN"));
        let json = serde_json::to_string(&v).unwrap();
        assert!(!json.contains("secret"), "passwords are never read");
    }

    #[test]
    fn finds_the_nvme_controller() {
        assert_eq!(nvme_controller("nvme0n1").as_deref(), Some("nvme0"));
        assert_eq!(nvme_controller("nvme12n3").as_deref(), Some("nvme12"));
        for bad in ["sda", "nvme0", "nvme0n1p1", "../nvme0n1"] {
            assert_eq!(nvme_controller(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_nvme_identify_and_firmware_log() {
        let mut c = vec![0u8; 4096];
        c[24..24 + 9].copy_from_slice(b"Fast SSD ");
        c[64..72].copy_from_slice(b"2B2QEXM7");
        c[256] = 0x17; // OACS: self-test supported
        c[260] = 0b0000_0111; // 3 slots, slot 1 read-only
        c[263] = 4;
        c[265] = 1;
        c[266..268].copy_from_slice(&353u16.to_le_bytes());
        c[268..270].copy_from_slice(&358u16.to_le_bytes());
        c[516..520].copy_from_slice(&1u32.to_le_bytes());
        c[525] = 1;
        let v = nvme_identify_controller(&c).unwrap();
        assert_eq!(v["model"], "Fast SSD");
        assert_eq!(
            (v["firmware_slots"].as_u64(), v["slot1_read_only"].as_bool()),
            (Some(3), Some(true))
        );
        assert_eq!(
            (
                v["warning_celsius"].as_i64(),
                v["critical_celsius"].as_i64()
            ),
            (Some(80), Some(85))
        );
        assert_eq!(
            (v["power_states"].as_u64(), v["self_test"].as_bool()),
            (Some(5), Some(true))
        );
        assert!(v.get("serial").is_none());
        assert!(nvme_identify_controller(&c[..100]).is_none());

        let mut n = vec![0u8; 4096];
        n[0..8].copy_from_slice(&1000u64.to_le_bytes());
        n[25] = 1; // two formats
        n[26] = 0; // the first is in use
        n[128..132].copy_from_slice(&(9u32 << 16 | 2 << 24).to_le_bytes());
        n[132..136].copy_from_slice(&(12u32 << 16).to_le_bytes());
        let v = nvme_identify_namespace(&n).unwrap();
        assert_eq!(v["size_bytes"].as_u64(), Some(512_000));
        assert_eq!(v["formats"][0]["block_size"].as_u64(), Some(512));
        assert_eq!(v["formats"][0]["in_use"], true);
        assert_eq!(v["formats"][1]["block_size"].as_u64(), Some(4096));
        assert_eq!(v["formats"][1]["performance"], "best");

        let mut f = vec![0u8; 512];
        f[0] = 0x21; // active slot 1, slot 2 at the next reset
        f[8..16].copy_from_slice(b"1.0.0   ");
        f[16..24].copy_from_slice(b"1.2.0   ");
        let v = nvme_firmware_log(&f).unwrap();
        assert_eq!(
            (v["active"].as_u64(), v["next"].as_u64()),
            (Some(1), Some(2))
        );
        assert_eq!(v["slots"][1]["version"], "1.2.0");
    }

    #[test]
    fn reads_self_test_logs() {
        let ata = r#"{"ata_smart_data":{"self_test":{"status":{"value":0,"string":"completed without error"}}},
            "ata_smart_self_test_log":{"standard":{"table":[{"type":{"value":1,"string":"Short offline"},
            "status":{"value":0,"string":"Completed without error","passed":true},"lifetime_hours":1200}]}}}"#;
        let v = self_tests(ata);
        assert_eq!(
            (v["supported"].as_bool(), v["running"].is_null()),
            (Some(true), true)
        );
        assert_eq!(v["tests"][0]["kind"], "Short offline");
        assert_eq!(v["tests"][0]["passed"], true);
        let nvme = r#"{"nvme_self_test_log":{"current_self_test_operation":{"value":1,"string":"Short self-test in progress"},
            "table":[{"self_test_code":{"value":2,"string":"Extended"},"self_test_result":{"value":7,"string":"Completed: failed segments"},"power_on_hours":50}]}}"#;
        let v = self_tests(nvme);
        assert_eq!(v["running"], "Short self-test in progress");
        assert_eq!(
            (
                v["tests"][0]["passed"].as_bool(),
                v["tests"][0]["hours"].as_u64()
            ),
            (Some(false), Some(50))
        );
        assert_eq!(self_tests("{}")["supported"], false);
    }

    #[test]
    fn reads_sudo_rules() {
        let text = "# comment\nDefaults\tenv_reset\nDefaults\tsecure_path=\"/usr/sbin:/usr/bin\"\nroot\tALL=(ALL:ALL) ALL\n%sudo\tALL=(ALL:ALL) ALL # admins\nriya ALL=(ALL) NOPASSWD: /usr/bin/apt, \\\n  /usr/bin/systemctl\nci ALL=(ALL) NOPASSWD: ALL\n#1001 ALL=(ALL) ALL\n@includedir /etc/sudoers.d\n";
        let r = sudo_rules("/etc/sudoers", text);
        let who: Vec<&str> = r.iter().map(|r| r.who.as_str()).collect();
        assert_eq!(
            who,
            [
                "Defaults",
                "Defaults",
                "root",
                "%sudo",
                "riya",
                "ci",
                "#1001",
                "@includedir"
            ]
        );
        assert_eq!(r[3].line, "%sudo\tALL=(ALL:ALL) ALL");
        assert!(r[3].all_commands && !r[3].no_password);
        assert_eq!(
            r[4].line,
            "riya ALL=(ALL) NOPASSWD: /usr/bin/apt, /usr/bin/systemctl"
        );
        assert!(r[4].no_password && !r[4].all_commands);
        assert!(r[5].no_password && r[5].all_commands);
        assert!(!r[1].all_commands);
        assert_eq!(
            sudoers_d_names(
                ["README", "90-users", "x.dpkg-old", "y~", "ok_1"]
                    .map(String::from)
                    .into_iter()
            ),
            ["90-users", "README", "ok_1"]
        );
    }

    #[test]
    fn finds_weak_ssh_settings() {
        let text = "port 22\nlistenaddress 0.0.0.0:22\nlistenaddress [::]:22\npermitrootlogin yes\npasswordauthentication yes\nmaxauthtries 6\nciphers chacha20-poly1305@openssh.com,aes256-cbc\nmacs hmac-sha2-256,hmac-sha1\n";
        let s = sshd_settings(text);
        assert_eq!(s["listenaddress"], "0.0.0.0:22, [::]:22");
        let w = sshd_weak(&s);
        assert!(w.contains(&("warning", "root can sign in with a password".into())));
        assert!(w.contains(&("warning", "Old ciphers allowed: aes256-cbc".into())));
        assert!(w.iter().any(|(_, t)| t.contains("hmac-sha1")));
        let safe = sshd_settings(
            "permitrootlogin prohibit-password\npasswordauthentication no\nkbdinteractiveauthentication no\n",
        );
        assert!(sshd_weak(&safe).is_empty());
    }

    #[test]
    fn sums_up_drive_health() {
        let nvme = r#"{"model_name":"PM991a","smart_status":{"passed":true},"nvme_smart_health_information_log":{"critical_warning":4,"percentage_used":93,"media_errors":0}}"#;
        let v = drive_health("nvme0n1", nvme).unwrap();
        assert_eq!(
            (v["life_used"].as_u64(), v["critical_warning"].as_u64()),
            (Some(93), Some(4))
        );
        assert_eq!(
            (v["reallocated"].as_u64(), v["failed"].as_bool()),
            (Some(0), Some(false))
        );
        let sata = r#"{"smart_status":{"passed":false},"ata_smart_attributes":{"table":[{"id":5,"raw":{"value":8}},{"id":197,"raw":{"value":2}}]}}"#;
        let v = drive_health("sda", sata).unwrap();
        assert_eq!(
            (v["reallocated"].as_u64(), v["pending"].as_u64()),
            (Some(8), Some(2))
        );
        assert_eq!(
            (v["life_used"].as_u64(), v["failed"].as_bool()),
            (Some(0), Some(true))
        );
        assert!(
            drive_health("sdb", r#"{"smartctl":{"exit_status":2}}"#).is_none(),
            "no answer is not a healthy drive"
        );
    }
}
