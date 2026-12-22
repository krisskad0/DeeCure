// SPDX-License-Identifier: Apache-2.0

//! Pure readers for the integrity checks: each takes the text a file or program gives and
//! returns what it means. No file or program access here, so tests feed saved text.

use std::collections::{BTreeMap, BTreeSet};

/// One package from `/var/lib/dpkg/status`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Pkg {
    /// Installed now (`install ok installed`), on any architecture.
    pub installed: bool,
    /// Removed, but its settings files are still there (`config-files`).
    pub config_left: bool,
    /// The installed version.
    pub version: String,
    /// The `Depends` field.
    pub depends: String,
    /// The `Priority` field.
    pub priority: String,
}

/// Every package dpkg knows, by name (architectures merged: installed on any counts).
pub fn dpkg_status(text: &str) -> BTreeMap<String, Pkg> {
    let mut out: BTreeMap<String, Pkg> = BTreeMap::new();
    for block in text.split("\n\n") {
        let mut name = None;
        let mut pkg = Pkg::default();
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("Package: ") {
                name = Some(v.trim().to_owned());
            } else if let Some(v) = line.strip_prefix("Status: ") {
                let v = v.trim();
                pkg.installed = v.ends_with(" installed");
                pkg.config_left = v.ends_with(" config-files");
            } else if let Some(v) = line.strip_prefix("Version: ") {
                pkg.version = v.trim().to_owned();
            } else if let Some(v) = line.strip_prefix("Depends: ") {
                pkg.depends = v.trim().to_owned();
            } else if let Some(v) = line.strip_prefix("Priority: ") {
                pkg.priority = v.trim().to_owned();
            }
        }
        let Some(name) = name else { continue };
        let e = out.entry(name).or_default();
        if pkg.installed || e.version.is_empty() {
            let was = e.installed;
            *e = Pkg {
                installed: was || pkg.installed,
                ..pkg
            };
        }
    }
    out
}

/// Packages whose last change in the dpkg logs was a removal: name to the date and time.
/// `logs` go oldest first.
pub fn removed_in_logs(logs: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for text in logs {
        for line in text.lines() {
            let f: Vec<&str> = line.split_whitespace().collect();
            let (Some(date), Some(time), Some(action), Some(pkg)) =
                (f.first(), f.get(1), f.get(2), f.get(3))
            else {
                continue;
            };
            let name = pkg.split(':').next().unwrap_or(pkg).to_owned();
            match *action {
                "remove" | "purge" => {
                    out.insert(name, format!("{date} {time}"));
                }
                "install" | "upgrade" => {
                    out.remove(&name);
                }
                _ => {}
            }
        }
    }
    out
}

/// The `python3.X` the `python3` package of this release uses, from its dependencies
/// (`python3.12 (>= 3.12.3-0~)`), such as `python3.12`.
pub fn python_version(depends: &str) -> Option<String> {
    depends
        .split(',')
        .map(|d| d.trim().split([' ', ':']).next().unwrap_or(""))
        .map(|d| d.trim_end_matches("-minimal"))
        .find(|d| {
            d.strip_prefix("python3.")
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .map(str::to_owned)
}

/// Lines with an error (`[E]`) from `findmnt --verify`, as (mount point, message). A missing
/// mount point folder is left out (systemd makes it at start), and so are entries `skip`
/// says are allowed to fail (`nofail`, `noauto`).
pub fn fstab_errors(text: &str, skip: &BTreeSet<String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut target = String::new();
    for line in text.lines() {
        if !line.starts_with(' ') {
            target = line.trim().to_owned();
            continue;
        }
        let Some(msg) = line.trim().strip_prefix("[E] ") else {
            continue;
        };
        if msg.contains("required target") || skip.contains(&target) {
            continue;
        }
        out.push((target.clone(), msg.to_owned()));
    }
    out
}

/// Mount points in an fstab whose options say a missing disk is fine (`nofail`, `noauto`).
pub fn fstab_may_fail(fstab: &str) -> BTreeSet<String> {
    fstab
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let opts = f.get(3)?;
            opts.split(',')
                .any(|o| o == "nofail" || o == "noauto")
                .then(|| f.get(1).map(|t| (*t).to_owned()))
                .flatten()
        })
        .collect()
}

/// Compares two kernel versions such as `6.8.0-47-generic` by their numbers.
pub fn kernel_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let nums = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect()
    };
    nums(a).cmp(&nums(b))
}

/// One software source line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Source {
    /// The file it is in.
    pub file: String,
    /// The line (one-line format) or the first line of its block (deb822).
    pub line: usize,
    /// Its addresses.
    pub uris: Vec<String>,
    /// Its suites, such as `noble-updates`.
    pub suites: Vec<String>,
    /// Its components, such as `main`.
    pub components: Vec<String>,
    /// The key file named by `signed-by`, when it names a file.
    pub signed_by: Option<String>,
}

/// Sources in the one-line format (`deb [signed-by=/k.gpg] https://x noble main`).
pub fn sources_one_line(file: &str, text: &str) -> Vec<Source> {
    let mut out = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let mut rest = match line.split_once(char::is_whitespace) {
            Some(("deb" | "deb-src", rest)) => rest.trim(),
            _ => continue,
        };
        let mut signed_by = None;
        if let Some(after) = rest.strip_prefix('[') {
            let Some((opts, tail)) = after.split_once(']') else {
                continue;
            };
            for opt in opts.split_whitespace() {
                if let Some(v) = opt.strip_prefix("signed-by=") {
                    signed_by = v.starts_with('/').then(|| v.to_owned());
                }
            }
            rest = tail.trim();
        }
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() < 2 {
            continue;
        }
        out.push(Source {
            file: file.to_owned(),
            line: n + 1,
            uris: vec![f[0].to_owned()],
            suites: vec![f[1].to_owned()],
            components: f[2..].iter().map(|s| (*s).to_owned()).collect(),
            signed_by,
        });
    }
    out
}

/// Sources in the deb822 format (`.sources` files). Blocks with `Enabled: no` are left out.
pub fn sources_deb822(file: &str, text: &str) -> Vec<Source> {
    let mut out = Vec::new();
    let mut start = 1;
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut key = String::new();
    let lines: Vec<&str> = text.lines().collect();
    for (n, raw) in lines.iter().chain(std::iter::once(&"")).enumerate() {
        if raw.trim().is_empty() {
            if !fields.is_empty() {
                let get = |k: &str| fields.get(k).cloned().unwrap_or_default();
                let words = |k: &str| -> Vec<String> {
                    get(k).split_whitespace().map(str::to_owned).collect()
                };
                let enabled = !get("enabled").trim().eq_ignore_ascii_case("no");
                if enabled
                    && get("types")
                        .split_whitespace()
                        .any(|t| t.starts_with("deb"))
                {
                    let signed = get("signed-by");
                    let signed = signed.trim();
                    out.push(Source {
                        file: file.to_owned(),
                        line: start,
                        uris: words("uris"),
                        suites: words("suites"),
                        components: words("components"),
                        signed_by: (signed.starts_with('/') && !signed.contains(' '))
                            .then(|| signed.to_owned()),
                    });
                }
                fields.clear();
            }
            start = n + 2;
            continue;
        }
        if raw.starts_with('#') {
            continue;
        }
        if raw.starts_with([' ', '\t']) {
            if let Some(v) = fields.get_mut(&key) {
                v.push(' ');
                v.push_str(raw.trim());
            }
            continue;
        }
        if let Some((k, v)) = raw.split_once(':') {
            key = k.trim().to_ascii_lowercase();
            fields.insert(key.clone(), v.trim().to_owned());
        }
    }
    out
}

/// One Ubuntu release from `/usr/share/distro-info/ubuntu.csv`.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// Such as `24.04 LTS`.
    pub version: String,
    /// Such as `noble`.
    pub series: String,
    /// Release day (days since 1970), when known.
    pub released: Option<i64>,
    /// End of standard support (days since 1970), when known.
    pub eol: Option<i64>,
}

/// The releases in `ubuntu.csv` (`version,codename,series,created,release,eol,...`).
pub fn releases(csv: &str) -> Vec<Release> {
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
    let col = |name: &str| header.iter().position(|h| h.trim() == name);
    let (Some(v), Some(s), Some(r), Some(e)) =
        (col("version"), col("series"), col("release"), col("eol"))
    else {
        return Vec::new();
    };
    lines
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            Some(Release {
                version: f.get(v)?.trim().to_owned(),
                series: f.get(s)?.trim().to_owned(),
                released: f
                    .get(r)
                    .and_then(|d| super::super::health::days_from_date(d)),
                eol: f
                    .get(e)
                    .and_then(|d| super::super::health::days_from_date(d)),
            })
        })
        .collect()
}

/// The release a suite names (`noble-updates` and `noble/mongodb-org/6.0` name `noble`).
pub fn suite_release(suite: &str) -> &str {
    let base = suite.split('/').next().unwrap_or(suite);
    base.split('-').next().unwrap_or(base)
}

/// True when the keyring in `gpg --show-keys --with-colons` output can still sign: a key or
/// subkey that signs, is not expired or revoked, under a primary key that is not either.
/// `None` when the output holds no key.
pub fn keyring_usable(colons: &str, now_s: i64) -> Option<bool> {
    let mut any = false;
    let mut primary_ok = false;
    let ok = |f: &[&str]| -> bool {
        let validity = f.get(1).copied().unwrap_or("");
        let expires = f.get(6).and_then(|e| e.parse::<i64>().ok());
        !matches!(validity, "e" | "r") && expires.is_none_or(|e| e > now_s)
    };
    for line in colons.lines() {
        let f: Vec<&str> = line.split(':').collect();
        let caps = f.get(11).copied().unwrap_or("");
        match f.first().copied() {
            Some("pub") => {
                any = true;
                primary_ok = ok(&f);
                if primary_ok && caps.contains('s') {
                    return Some(true);
                }
            }
            Some("sub") if primary_ok && ok(&f) && caps.contains('s') => return Some(true),
            _ => {}
        }
    }
    any.then_some(false)
}

/// One package in `apt-cache policy` output.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Policy {
    /// The installed version, if any.
    pub installed: Option<String>,
    /// The version apt would install.
    pub candidate: Option<String>,
    /// Each version and the sources that offer it (`/var/lib/dpkg/status` left out).
    pub versions: Vec<(String, Vec<String>)>,
}

/// `apt-cache policy <packages>` output, by package.
pub fn apt_policy(text: &str) -> BTreeMap<String, Policy> {
    let mut out: BTreeMap<String, Policy> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if !line.starts_with(' ') && line.ends_with(':') {
            let name = line.trim_end_matches(':').to_owned();
            out.entry(name.clone()).or_default();
            current = Some(name);
            continue;
        }
        let Some(p) = current.as_ref().and_then(|n| out.get_mut(n)) else {
            continue;
        };
        let t = line.trim();
        let none = |v: &str| (v != "(none)").then(|| v.to_owned());
        if let Some(v) = t.strip_prefix("Installed: ") {
            p.installed = none(v.trim());
        } else if let Some(v) = t.strip_prefix("Candidate: ") {
            p.candidate = none(v.trim());
        } else if t == "Version table:" {
        } else if line.starts_with(" *** ")
            || (line.starts_with("     ") && !line.starts_with("      "))
        {
            let v = t
                .trim_start_matches("*** ")
                .split_whitespace()
                .next()
                .unwrap_or("");
            p.versions.push((v.to_owned(), Vec::new()));
        } else if line.starts_with("        ") {
            let src = t.split_once(' ').map(|(_, s)| s.trim()).unwrap_or(t);
            if let Some((_, sources)) = p.versions.last_mut()
                && src != "/var/lib/dpkg/status"
            {
                sources.push(src.to_owned());
            }
        }
    }
    out
}

impl Policy {
    /// The sources that offer the installed version.
    pub fn installed_sources(&self) -> Option<&[String]> {
        let v = self.installed.as_ref()?;
        self.versions
            .iter()
            .find(|(ver, _)| ver == v)
            .map(|(_, s)| s.as_slice())
    }
}

/// The packages `apt-get -s check` says have unmet dependencies.
pub fn unmet(text: &str) -> Vec<String> {
    let mut out: Vec<String> = text
        .lines()
        .filter_map(|l| {
            let (pkg, rest) = l.trim().split_once(" : ")?;
            let kind = rest.split(':').next()?.trim();
            matches!(
                kind,
                "Depends" | "PreDepends" | "Breaks" | "Conflicts" | "Recommends"
            )
            .then(|| pkg.trim().to_owned())
        })
        .collect();
    out.dedup();
    out
}

/// Libraries in `/usr/local/lib` with the same name as one in `/lib` or `/usr/lib`, from
/// `ldconfig -p`: (the `/usr/local` file, the system file).
pub fn shadowed_libraries(ldconfig: &str) -> Vec<(String, String)> {
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in ldconfig.lines().skip(1) {
        let Some((name, path)) = line.trim().split_once(" => ") else {
            continue;
        };
        by.entry(name.trim().to_owned())
            .or_default()
            .push(path.trim().to_owned());
    }
    let mut out = Vec::new();
    for paths in by.values() {
        let local = paths.iter().find(|p| p.starts_with("/usr/local/"));
        let system = paths
            .iter()
            .find(|p| p.starts_with("/lib") || p.starts_with("/usr/lib"));
        if let (Some(l), Some(s)) = (local, system) {
            out.push((l.clone(), s.clone()));
        }
    }
    out
}

/// What is wrong in `/etc/environment`, as (line number, the line, why). That file is read
/// by pam_env: plain `NAME=value` or `NAME="value"`, no `export`, no `$` expansion.
pub fn environment_problems(text: &str) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let why = if line.starts_with("export ") {
            Some("this file does not understand `export`".to_owned())
        } else if let Some((name, value)) = line.split_once('=') {
            let name_ok = !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !name.starts_with(|c: char| c.is_ascii_digit());
            if !name_ok {
                Some(format!("`{name}` is not a variable name"))
            } else if value.contains('$') {
                Some("this file never expands `$`, so the text is used as it is".to_owned())
            } else if name == "PATH"
                && !value
                    .trim_matches('"')
                    .split(':')
                    .any(|p| p == "/usr/bin" || p == "/bin")
            {
                Some("this PATH has no /usr/bin".to_owned())
            } else {
                None
            }
        } else {
            Some("it is not NAME=value".to_owned())
        };
        if let Some(why) = why {
            out.push((n + 1, line.to_owned(), why));
        }
    }
    out
}

/// One `/etc/passwd` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    /// The user name.
    pub name: String,
    /// The primary group ID.
    pub gid: u32,
    /// The home folder.
    pub home: String,
    /// The shell.
    pub shell: String,
}

/// The `/etc/passwd` entry with this UID.
pub fn account(passwd: &str, uid: u32) -> Option<Account> {
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 7 && f[2].parse::<u32>().ok()? == uid).then(|| Account {
            name: f[0].to_owned(),
            gid: f[3].parse().unwrap_or(0),
            home: f[5].to_owned(),
            shell: f[6].to_owned(),
        })
    })
}

/// The members of a group in `/etc/group`, and its GID.
pub fn group(groups: &str, name: &str) -> Option<(u32, Vec<String>)> {
    groups.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 4 && f[0] == name).then(|| {
            (
                f[2].parse().unwrap_or(u32::MAX),
                f[3].split(',')
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned)
                    .collect(),
            )
        })
    })
}

/// `(has the host name, has localhost)` in `/etc/hosts`.
pub fn hosts_names(hosts: &str, hostname: &str) -> (bool, bool) {
    let mut name = false;
    let mut localhost = false;
    for line in hosts.lines() {
        let line = line.split('#').next().unwrap_or("");
        let mut f = line.split_whitespace();
        if f.next().is_none() {
            continue;
        }
        for n in f {
            name |= n.eq_ignore_ascii_case(hostname);
            localhost |= n == "localhost";
        }
    }
    (name, localhost)
}

/// Milliseconds since 1970 for an RFC 3339 time such as `2026-12-21T10:51:15+05:30`.
pub fn rfc3339_ms(t: &str) -> Option<i64> {
    let days = super::super::health::days_from_date(t)?;
    let time = t.get(11..19)?;
    let mut p = time.split(':');
    let (h, m, s): (i64, i64, i64) = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    let rest = &t[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = if rest == "Z" || rest.is_empty() {
        0
    } else {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let mut q = rest[1..].split(':');
        let (oh, om): (i64, i64) = (
            q.next()?.parse().ok()?,
            q.next().unwrap_or("0").parse().ok()?,
        );
        sign * (oh * 3600 + om * 60)
    };
    Some(((days * 86_400) + h * 3600 + m * 60 + s - offset) * 1000)
}

/// Snap changes that failed 3 or more times since `since_ms`, from `snap changes --abs-time`:
/// (summary, times).
pub fn snap_failures(text: &str, since_ms: i64) -> Vec<(String, usize)> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 5 || f[1] != "Error" {
            continue;
        }
        if rfc3339_ms(f[2]).is_some_and(|t| t >= since_ms) {
            // The summary starts after the ready time (or after "-" when it never finished).
            *count.entry(f[4..].join(" ")).or_default() += 1;
        }
    }
    count.into_iter().filter(|(_, n)| *n >= 3).collect()
}

/// `(type, base)` from a snap's `meta/snap.yaml`. An app without `base` uses `core`.
pub fn snap_meta(yaml: &str) -> (String, String) {
    let get = |k: &str| {
        yaml.lines()
            .find_map(|l| l.strip_prefix(k))
            .map(|v| v.trim().trim_matches(['"', '\'']).to_owned())
    };
    let kind = get("type:").unwrap_or_else(|| "app".into());
    let base = get("base:").unwrap_or_else(|| "core".into());
    (kind, base)
}

/// Flatpak apps whose runtime is not installed: (app, runtime, installation). `apps` is
/// `flatpak list --app --columns=application,runtime,installation`; `runtimes` is
/// `flatpak list --runtime --columns=application,arch,branch,installation`.
pub fn flatpak_missing(apps: &str, runtimes: &str) -> Vec<(String, String, String)> {
    let have: BTreeSet<String> = runtimes
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 3).then(|| format!("{}/{}/{}", f[0], f[1], f[2]))
        })
        .collect();
    apps.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let (app, runtime) = (f.first()?.trim(), f.get(1)?.trim());
            (!runtime.is_empty() && !have.contains(runtime)).then(|| {
                (
                    app.to_owned(),
                    runtime.to_owned(),
                    f.get(2).map_or("system", |s| s.trim()).to_owned(),
                )
            })
        })
        .collect()
}

/// Changed files of a package from `dpkg --verify`: checksum changed, and not a settings
/// file (people change those on purpose). Unreadable files show `?`, not `5`, so they are
/// never counted.
pub fn verify_changed(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.get(2..3) == Some("5"))
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let _flags = f.next()?;
            let next = f.next()?;
            if next == "c" {
                return None;
            }
            Some(next.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpkg_status_and_logs() {
        let s = dpkg_status(
            "Package: python3\nStatus: install ok installed\nPriority: important\nVersion: 3.12.3-0ubuntu2\nDepends: python3.12 (>= 3.12.3-0~), libpython3-stdlib (= 3.12.3-0ubuntu2)\n\n\
             Package: gdm3\nStatus: deinstall ok config-files\nVersion: 46.0-2ubuntu1\n\n\
             Package: libc6\nArchitecture: i386\nStatus: deinstall ok config-files\n\n\
             Package: libc6\nArchitecture: amd64\nStatus: install ok installed\nVersion: 2.39\n",
        );
        assert!(s["python3"].installed);
        assert_eq!(
            python_version(&s["python3"].depends).as_deref(),
            Some("python3.12")
        );
        assert!(!s["gdm3"].installed && s["gdm3"].config_left);
        assert!(s["libc6"].installed);
        assert_eq!(
            python_version("python3.12-minimal (>= 3.12)").as_deref(),
            Some("python3.12")
        );
        assert_eq!(python_version("libc6, python3-minimal"), None);

        let removed = removed_in_logs(&[
            "2026-12-01 10:00:00 install sudo:amd64 <none> 1.9\n2026-12-01 10:00:01 remove gdm3:amd64 46 <none>\n".into(),
            "2026-12-20 09:00:00 purge python3:amd64 3.12 <none>\n2026-12-20 09:10:00 install gdm3:amd64 <none> 46\n".into(),
        ]);
        assert_eq!(
            removed.get("python3").map(String::as_str),
            Some("2026-12-20 09:00:00")
        );
        assert!(!removed.contains_key("gdm3"), "installed again later");
        assert!(!removed.contains_key("sudo"));
    }

    #[test]
    fn fstab_errors_skip_missing_folders_and_nofail() {
        let fstab = "UUID=a / ext4 defaults 0 1\nUUID=dead /mnt/usb ext4 defaults,nofail 0 2\nUUID=gone /mnt/data ext4 defaults 0 2\n";
        let skip = fstab_may_fail(fstab);
        assert!(skip.contains("/mnt/usb"));
        let out = fstab_errors(
            "/mnt/usb\n   [E] unreachable on boot required source: UUID=dead\n/mnt/data\n   [E] unreachable on boot required target: No such file or directory\n   [E] unreachable on boot required source: UUID=gone\n/\n   [W] cannot detect on-disk filesystem type (Permission denied)\n",
            &skip,
        );
        assert_eq!(
            out,
            [(
                "/mnt/data".to_owned(),
                "unreachable on boot required source: UUID=gone".to_owned()
            )]
        );
    }

    #[test]
    fn kernels_sort_by_number() {
        let mut k = vec!["6.8.0-9-generic", "6.8.0-47-generic", "6.11.0-1-generic"];
        k.sort_by(|a, b| kernel_cmp(a, b));
        assert_eq!(
            k,
            ["6.8.0-9-generic", "6.8.0-47-generic", "6.11.0-1-generic"]
        );
    }

    #[test]
    fn sources_in_both_formats() {
        let one = sources_one_line(
            "/etc/apt/sources.list.d/m.list",
            "# x\ndeb [ signed-by=/usr/share/keyrings/m.gpg ] https://repo.mongodb.org/apt/ubuntu jammy/mongodb-org/6.0 multiverse\ndeb http://x noble main # note\n",
        );
        assert_eq!(one.len(), 2);
        assert_eq!(
            one[0].signed_by.as_deref(),
            Some("/usr/share/keyrings/m.gpg")
        );
        assert_eq!(suite_release(&one[0].suites[0]), "jammy");
        assert_eq!(one[1].line, 3);
        let deb822 = sources_deb822(
            "/etc/apt/sources.list.d/ubuntu.sources",
            "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu/\nSuites: noble noble-updates\nComponents: main\nSigned-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg\n\nTypes: deb\nEnabled: no\nURIs: http://x\nSuites: jammy\n\nTypes: deb\nURIs: http://y\nSuites: stable\nSigned-By:\n -----BEGIN PGP PUBLIC KEY BLOCK-----\n .\n abc\n",
        );
        assert_eq!(deb822.len(), 2, "the turned-off block is left out");
        assert_eq!(deb822[0].suites, ["noble", "noble-updates"]);
        assert_eq!(suite_release("noble-updates"), "noble");
        assert_eq!(deb822[1].signed_by, None, "an inline key is not a file");
        assert_eq!(deb822[1].line, 12);
    }

    #[test]
    fn releases_and_keys() {
        let r = releases(
            "version,codename,series,created,release,eol,eol-server\n24.04 LTS,Noble Numbat,noble,2023-10-26,2024-04-25,2029-05-31,2029-05-31\n",
        );
        assert_eq!(r[0].series, "noble");
        assert!(r[0].eol.unwrap() > r[0].released.unwrap());
        let now = 1_800_000_000;
        assert_eq!(
            keyring_usable("pub:-:4096:1:A:1645629114:1803309114::-:::scSC::\n", now),
            Some(true)
        );
        assert_eq!(
            keyring_usable("pub:-:4096:1:A:1645629114:1700000000::-:::scSC::\n", now),
            Some(false)
        );
        assert_eq!(
            keyring_usable(
                "pub:-:4096:1:A:1:::-:::cC::\nsub:e:4096:1:B:1:1700000000:::::s::\nsub:-:4096:1:C:1:1900000000:::::s::\n",
                now
            ),
            Some(true),
            "a signing subkey that has not expired"
        );
        assert_eq!(keyring_usable("", now), None);
    }

    #[test]
    fn apt_policy_and_unmet() {
        let p = apt_policy(
            "libc6:\n  Installed: 2.39-0ubuntu8.3\n  Candidate: 2.39-0ubuntu8.3\n  Version table:\n *** 2.39-0ubuntu8.3 500\n        500 http://archive.ubuntu.com/ubuntu noble-updates/main amd64 Packages\n        100 /var/lib/dpkg/status\n     2.39-0ubuntu8 500\n        500 http://archive.ubuntu.com/ubuntu noble/main amd64 Packages\n\
             systemd:\n  Installed: 255.4-1ppa1\n  Candidate: 255.4-1ppa1\n  Version table:\n *** 255.4-1ppa1 100\n        100 /var/lib/dpkg/status\n\
             gone:\n  Installed: (none)\n  Candidate: 1.0\n  Version table:\n     1.0 500\n        500 http://x noble-security/main amd64 Packages\n",
        );
        assert_eq!(p["libc6"].installed_sources().unwrap().len(), 1);
        assert!(p["systemd"].installed_sources().unwrap().is_empty());
        assert_eq!(p["gone"].installed, None);
        assert_eq!(p["gone"].candidate.as_deref(), Some("1.0"));
        assert_eq!(
            unmet(
                "The following packages have unmet dependencies:\n foo : Depends: bar (>= 2) but it is not installed\n       Depends: baz\n qux : Breaks: foo\nE: Unmet dependencies.\n"
            ),
            ["foo", "qux"]
        );
    }

    #[test]
    fn libraries_environment_accounts_hosts() {
        assert_eq!(
            shadowed_libraries(
                "3 libs found\n\tlibssl.so.3 (libc6,x86-64) => /usr/local/lib/libssl.so.3\n\tlibssl.so.3 (libc6,x86-64) => /lib/x86_64-linux-gnu/libssl.so.3\n\tlibz.so.1 (libc6,x86-64) => /lib/x86_64-linux-gnu/libz.so.1\n"
            ),
            [(
                "/usr/local/lib/libssl.so.3".to_owned(),
                "/lib/x86_64-linux-gnu/libssl.so.3".to_owned()
            )]
        );
        let env = environment_problems(
            "PATH=\"/usr/local/bin:/usr/bin\"\n# c\nexport JAVA_HOME=/x\nPATH=\"$PATH:/opt\"\nLANG=en\njunk\n",
        );
        assert_eq!(env.iter().map(|e| e.0).collect::<Vec<_>>(), [3, 4, 6]);
        assert!(
            environment_problems("PATH=\"/opt/bin\"\n")[0]
                .2
                .contains("/usr/bin")
        );
        let a = account(
            "root:x:0:0:root:/root:/bin/bash\nkk:x:1000:1000:K,,,:/home/kk:/bin/zsh\n",
            1000,
        )
        .unwrap();
        assert_eq!(
            (a.name.as_str(), a.home.as_str(), a.shell.as_str(), a.gid),
            ("kk", "/home/kk", "/bin/zsh", 1000)
        );
        assert_eq!(
            group("sudo:x:27:kk,ann\nadm:x:4:\n", "sudo"),
            Some((27, vec!["kk".into(), "ann".into()]))
        );
        assert_eq!(
            hosts_names("127.0.0.1 localhost\n127.0.1.1\tLaptop # me\n", "laptop"),
            (true, true)
        );
        assert_eq!(hosts_names("::1 ip6-localhost\n", "laptop"), (false, false));
    }

    #[test]
    fn snaps_flatpaks_and_verify() {
        let t = rfc3339_ms("2026-12-21T10:51:15+05:30").unwrap();
        assert_eq!(t, rfc3339_ms("2026-12-21T05:21:15Z").unwrap());
        let text = "ID   Status  Spawn                      Ready                      Summary\n\
            1  Error  2026-12-21T10:00:00Z  2026-12-21T10:01:00Z  Auto-refresh snap \"firefox\"\n\
            2  Error  2026-12-21T11:00:00Z  2026-12-21T11:01:00Z  Auto-refresh snap \"firefox\"\n\
            3  Error  2026-12-21T12:00:00Z  2026-12-21T12:01:00Z  Auto-refresh snap \"firefox\"\n\
            4  Done   2026-12-21T13:00:00Z  2026-12-21T13:01:00Z  Auto-refresh snap \"code\"\n";
        assert_eq!(
            snap_failures(text, rfc3339_ms("2026-12-21T00:00:00Z").unwrap()),
            [("Auto-refresh snap \"firefox\"".to_owned(), 3)]
        );
        assert!(snap_failures(text, rfc3339_ms("2026-12-21T11:30:00Z").unwrap()).is_empty());
        assert_eq!(
            snap_meta("name: firefox\nbase: core24\n"),
            ("app".into(), "core24".into())
        );
        assert_eq!(snap_meta("name: core22\ntype: base\n").0, "base");
        assert_eq!(snap_meta("name: old\n").1, "core");
        assert_eq!(
            flatpak_missing(
                "com.a.App\torg.kde.Platform/x86_64/6.9\tsystem\ncom.b.App\torg.gnome.Platform/x86_64/46\tuser\n",
                "org.kde.Platform\tx86_64\t6.9\tsystem\n"
            ),
            [(
                "com.b.App".to_owned(),
                "org.gnome.Platform/x86_64/46".to_owned(),
                "user".to_owned()
            )]
        );
        assert_eq!(
            verify_changed(
                "??5?????? c /etc/sudoers\n????????? c /etc/sudoers.d/README\n??5??????   /usr/bin/sudo\n"
            ),
            ["/usr/bin/sudo"]
        );
    }
}
