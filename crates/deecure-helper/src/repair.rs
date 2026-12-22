// SPDX-License-Identifier: Apache-2.0

//! System repairs that edit or rename one fixed file (docs/01-product/system-breakage/).
//! Each puts back Ubuntu's own default. Before an edit, the file as it was is kept in
//! `/var/lib/deecure/backup`, and the undo ([`Call::RestoreBackup`]) puts that copy back.
//!
//! Review rules: fixed paths only, every input checked, links never followed, and nothing is
//! ever done to a path outside the lists in `deecure_core::fix`.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use deecure_core::fix::{self, BACKUP_FILES, Call, DEFAULT_PATH, HOME_PATHS, SYSTEM_MODES};
use serde_json::{Value, json};

/// Mount points `nofail` is never added to: the computer needs them to start.
const FSTAB_PROTECTED: &[&str] = &["/", "/usr", "/var", "/boot", "/boot/efi", "/home"];
const BACKUP_DIR: &str = "/var/lib/deecure/backup";
const STUB: &str = "../run/systemd/resolve/stub-resolv.conf";
/// How many entries a home repair may touch, so a huge folder cannot keep it busy for long.
const MAX_ENTRIES: usize = 200_000;

/// What a repair did: a message and the call that takes it back.
pub type Done = Result<(String, Option<Call>), String>;

fn at(root: &Path, absolute: &str) -> PathBuf {
    root.join(absolute.trim_start_matches('/'))
}

/// Carries out a repair call, or `None` for other calls. `uid` is the caller's user ID.
pub fn apply(call: &Call, root: &Path, uid: u32) -> Option<Done> {
    Some(match call {
        Call::SetAptSource { file, enabled } => rename_toggle(
            root,
            "/etc/apt/sources.list.d",
            file,
            *enabled,
            |base| base.ends_with(".list") || base.ends_with(".sources"),
            |name, on| Call::SetAptSource {
                file: name,
                enabled: on,
            },
        ),
        Call::SetSudoersFile { file, enabled } => {
            if *enabled
                && let Some(base) = file.strip_suffix(".disabled")
                && !sudoers_valid(&at(root, &format!("/etc/sudoers.d/{file}")))
            {
                return Some(Err(format!(
                    "{base} still has an error, so turning it back on would break sudo again"
                )));
            }
            rename_toggle(
                root,
                "/etc/sudoers.d",
                file,
                *enabled,
                |base| !base.contains('.') && base != "README",
                |name, on| Call::SetSudoersFile {
                    file: name,
                    enabled: on,
                },
            )
        }
        Call::SetFstabNofail { target } => fstab_nofail(root, target),
        Call::ResetEnvironmentPath => {
            edit(root, "/etc/environment", |text| Ok(reset_environment(text)))
        }
        Call::AddHostsName => {
            let name = std::fs::read_to_string(at(root, "/etc/hostname"))
                .or_else(|_| std::fs::read_to_string(at(root, "/proc/sys/kernel/hostname")))
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            if !is_hostname(&name) {
                return Some(Err(format!("'{name}' is not a host name")));
            }
            edit(root, "/etc/hosts", |text| add_hosts_name(text, &name))
        }
        Call::ResetResolvConf => reset_resolv(root),
        Call::RestoreBackup { file } => restore(root, file),
        Call::ResetPermissions { path } => reset_permissions(root, path),
        Call::FixHomeOwnership => fix_home(root, uid),
        Call::ResetShell => reset_shell(root, uid),
        _ => return None,
    })
}

/// Renames `<dir>/<file>` to `<file>.disabled` (off) or back (on).
fn rename_toggle(
    root: &Path,
    dir: &str,
    file: &str,
    enabled: bool,
    allowed: impl Fn(&str) -> bool,
    undo: impl Fn(String, bool) -> Call,
) -> Done {
    if !fix::is_plain_file_name(file) {
        return Err(format!("'{file}' is not a plain file name"));
    }
    let (from, to) = if enabled {
        let base = file
            .strip_suffix(".disabled")
            .ok_or_else(|| format!("{file} is not a turned-off file"))?;
        (file.to_owned(), base.to_owned())
    } else {
        (file.to_owned(), format!("{file}.disabled"))
    };
    let base = if enabled { &to } else { &from };
    if !allowed(base) {
        return Err(format!("{base} is not a file DeeCure turns on or off here"));
    }
    let src = at(root, &format!("{dir}/{from}"));
    let dst = at(root, &format!("{dir}/{to}"));
    let meta = std::fs::symlink_metadata(&src).map_err(|e| format!("{dir}/{from}: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("{dir}/{from} is not a plain file"));
    }
    if std::fs::symlink_metadata(&dst).is_ok() {
        return Err(format!("{dir}/{to} already exists"));
    }
    std::fs::rename(&src, &dst).map_err(|e| format!("could not rename {dir}/{from}: {e}"))?;
    let message = if enabled {
        format!("{dir}/{to} is on again")
    } else {
        format!("{dir}/{from} is off (now {to})")
    };
    Ok((message, Some(undo(to, !enabled))))
}

fn sudoers_valid(file: &Path) -> bool {
    std::process::Command::new("/usr/sbin/visudo")
        .args(["-c", "-q", "-f"])
        .arg(file)
        .env_clear()
        .env("LC_ALL", "C")
        .status()
        .is_ok_and(|s| s.success())
}

fn backup_path(root: &Path, file: &str) -> PathBuf {
    at(root, BACKUP_DIR).join(file.trim_start_matches('/').replace('/', "-"))
}

/// Keeps the file (or link) as it is now, for the undo.
fn keep(root: &Path, file: &str) -> Result<(), String> {
    let path = at(root, file);
    let saved = match std::fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() => json!({
            "link": std::fs::read_link(&path).map_err(|e| e.to_string())?.to_string_lossy()
        }),
        Ok(m) => json!({
            "text": std::fs::read_to_string(&path).map_err(|e| format!("{file}: {e}"))?,
            "mode": m.permissions().mode() & 0o7777,
        }),
        Err(_) => json!({ "missing": true }),
    };
    let dir = at(root, BACKUP_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{BACKUP_DIR}: {e}"))?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    write_file(&backup_path(root, file), &saved.to_string(), 0o600)
}

/// Writes a file in one step, so a crash never leaves it half written.
fn write_file(path: &Path, text: &str, mode: u32) -> Result<(), String> {
    let tmp = path.with_extension("deecure-tmp");
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)))
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// Edits a text file: keeps a copy, writes the new text with the old mode.
fn edit(root: &Path, file: &str, change: impl Fn(&str) -> Result<String, String>) -> Done {
    let path = at(root, file);
    let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("{file}: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("{file} is not a plain file"));
    }
    let old = std::fs::read_to_string(&path).map_err(|e| format!("{file}: {e}"))?;
    let new = change(&old)?;
    if new == old {
        return Err(format!("{file} already has it"));
    }
    keep(root, file)?;
    write_file(&path, &new, meta.permissions().mode() & 0o7777)?;
    Ok((
        format!("{file} changed; a copy of the old one is kept for the undo"),
        Some(Call::RestoreBackup { file: file.into() }),
    ))
}

/// The fstab text with `nofail` added to the options of the one line for `target`.
pub fn add_nofail(text: &str, target: &str) -> Result<String, String> {
    let mut found = 0;
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if line.trim_start().starts_with('#') || fields.get(1) != Some(&target) {
            out.push(line.to_owned());
            continue;
        }
        found += 1;
        let mut f: Vec<String> = fields.iter().map(|s| (*s).to_owned()).collect();
        while f.len() < 4 {
            f.push(if f.len() == 2 {
                "auto".into()
            } else {
                "defaults".into()
            });
        }
        if f[3].split(',').any(|o| o == "nofail") {
            return Err(format!("the {target} line already has nofail"));
        }
        f[3] = format!("{},nofail", f[3]);
        out.push(f.join("\t"));
    }
    match found {
        1 => Ok(out.join("\n") + if text.ends_with('\n') { "\n" } else { "" }),
        0 => Err(format!("/etc/fstab has no line for {target}")),
        _ => Err(format!(
            "/etc/fstab has {found} lines for {target}; fix it by hand"
        )),
    }
}

fn fstab_nofail(root: &Path, target: &str) -> Done {
    if !target.starts_with('/')
        || target.contains(char::is_whitespace)
        || FSTAB_PROTECTED.contains(&target)
    {
        return Err(format!("DeeCure does not add nofail to {target}"));
    }
    let done = edit(root, "/etc/fstab", |text| add_nofail(text, target))?;
    daemon_reload(root);
    Ok(done)
}

/// systemd reads fstab again, so the change counts from now on.
fn daemon_reload(root: &Path) {
    if root == Path::new("/") {
        let _ = std::process::Command::new("/usr/bin/systemctl")
            .arg("daemon-reload")
            .env_clear()
            .status();
    }
}

/// `/etc/environment` with Ubuntu's PATH line, no `export`, and `$` lines turned off.
pub fn reset_environment(text: &str) -> String {
    let path_line = format!("PATH=\"{DEFAULT_PATH}\"");
    let mut has_path = false;
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            out.push(raw.to_owned());
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let name = line.split('=').next().unwrap_or("");
        if name == "PATH" {
            if !has_path {
                out.push(path_line.clone());
            }
            has_path = true;
        } else if line.contains('$') || !line.contains('=') {
            out.push(format!(
                "# {line}   (turned off by DeeCure: this file does not expand $)"
            ));
        } else {
            out.push(line.to_owned());
        }
    }
    if !has_path {
        out.insert(0, path_line);
    }
    out.join("\n") + "\n"
}

fn is_hostname(s: &str) -> bool {
    (1..=253).contains(&s.len())
        && !s.starts_with(['-', '.'])
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

/// `/etc/hosts` with the localhost line and `127.0.1.1 <name>`, as Ubuntu writes them.
pub fn add_hosts_name(text: &str, name: &str) -> Result<String, String> {
    let mut has_name = false;
    let mut has_localhost = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let mut f = line.split_whitespace();
        if f.next().is_none() {
            continue;
        }
        for n in f {
            has_name |= n.eq_ignore_ascii_case(name);
            has_localhost |= n == "localhost";
        }
    }
    if has_name && has_localhost {
        return Err(format!("/etc/hosts already has localhost and {name}"));
    }
    let mut head = String::new();
    if !has_localhost {
        head.push_str("127.0.0.1\tlocalhost\n");
    }
    if !has_name {
        head.push_str(&format!("127.0.1.1\t{name}\n"));
    }
    Ok(head + text)
}

fn reset_resolv(root: &Path) -> Done {
    let file = "/etc/resolv.conf";
    if !at(root, "/run/systemd/resolve/stub-resolv.conf").exists() {
        return Err("systemd-resolved is not running, so its stub file is missing".into());
    }
    let path = at(root, file);
    if std::fs::read_link(&path).is_ok_and(|t| t == Path::new(STUB)) {
        return Err("/etc/resolv.conf already points to systemd-resolved".into());
    }
    keep(root, file)?;
    let tmp = at(root, "/etc/.resolv.conf.deecure-tmp");
    let _ = std::fs::remove_file(&tmp);
    symlink(STUB, &tmp)
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| format!("could not link /etc/resolv.conf: {e}"))?;
    Ok((
        "/etc/resolv.conf points to systemd-resolved again".into(),
        Some(Call::RestoreBackup { file: file.into() }),
    ))
}

fn restore(root: &Path, file: &str) -> Done {
    if !BACKUP_FILES.contains(&file) {
        return Err(format!("{file} has no copy DeeCure can put back"));
    }
    let backup = backup_path(root, file);
    let saved: Value = std::fs::read_to_string(&backup)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| format!("no copy of {file} is kept"))?;
    let path = at(root, file);
    if let Some(link) = saved["link"].as_str() {
        let tmp = path.with_extension("deecure-tmp");
        let _ = std::fs::remove_file(&tmp);
        symlink(link, &tmp)
            .and_then(|()| std::fs::rename(&tmp, &path))
            .map_err(|e| format!("could not put back {file}: {e}"))?;
    } else if let Some(text) = saved["text"].as_str() {
        let mode = saved["mode"].as_u64().map_or(0o644, |m| m as u32);
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            let _ = std::fs::remove_file(&path);
        }
        write_file(&path, text, mode)?;
    } else if saved["missing"].as_bool() == Some(true) {
        let _ = std::fs::remove_file(&path);
    } else {
        return Err(format!("the copy of {file} cannot be read"));
    }
    let _ = std::fs::remove_file(&backup);
    if file == "/etc/fstab" {
        daemon_reload(root);
    }
    Ok((format!("{file} is back as it was"), None))
}

fn group_id(root: &Path, name: &str) -> Option<u32> {
    if name == "root" {
        return Some(0);
    }
    std::fs::read_to_string(at(root, "/etc/group"))
        .ok()?
        .lines()
        .find_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            (f.len() >= 3 && f[0] == name)
                .then(|| f[2].parse().ok())
                .flatten()
        })
}

fn reset_permissions(root: &Path, path: &str) -> Done {
    let Some((_, mode, _, group)) = SYSTEM_MODES.iter().find(|m| m.0 == path) else {
        return Err(format!("{path} is not a path DeeCure resets"));
    };
    let gid = group_id(root, group).ok_or_else(|| format!("the {group} group is missing"))?;
    let p = at(root, path);
    let meta = std::fs::symlink_metadata(&p).map_err(|e| format!("{path}: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{path} is a link; DeeCure does not change it"));
    }
    std::os::unix::fs::lchown(&p, Some(0), Some(gid))
        .and_then(|()| std::fs::set_permissions(&p, std::fs::Permissions::from_mode(*mode)))
        .map_err(|e| format!("could not set {path}: {e}"))?;
    Ok((format!("{path} is {mode:o}, root:{group} again"), None))
}

/// The caller's `/etc/passwd` entry: (name, primary group, home).
fn account(root: &Path, uid: u32) -> Result<(String, u32, String), String> {
    if uid == 0 {
        return Err("this repair is for a person's account, not root".into());
    }
    let passwd = std::fs::read_to_string(at(root, "/etc/passwd")).map_err(|e| e.to_string())?;
    passwd
        .lines()
        .find_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            (f.len() >= 7 && f[2].parse::<u32>().ok()? == uid).then(|| {
                (
                    f[0].to_owned(),
                    f[3].parse().unwrap_or(uid),
                    f[5].to_owned(),
                )
            })
        })
        .ok_or_else(|| format!("no account has UID {uid}"))
}

fn reset_shell(root: &Path, uid: u32) -> Done {
    let (name, _, _) = account(root, uid)?;
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        || name.starts_with('-')
    {
        return Err(format!("'{name}' is not a user name DeeCure changes"));
    }
    if !at(root, "/bin/bash").exists() {
        return Err("/bin/bash is missing".into());
    }
    let out = std::process::Command::new("/usr/sbin/usermod")
        .args(["-s", "/bin/bash", "--", &name])
        .env_clear()
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("could not run usermod: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "usermod failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok((format!("The shell of {name} is /bin/bash"), None))
}

/// Gives the paths in [`HOME_PATHS`] of the caller's home, and what root owns inside the ones
/// that root owns, back to the caller. Every step goes through open folders with links never
/// followed, so a link the user plants cannot lead outside the home.
fn fix_home(root: &Path, uid: u32) -> Done {
    use rustix::fs::{AtFlags, Mode, OFlags, fchown, open, statat};
    let (name, gid, home) = account(root, uid)?;
    if !home.starts_with('/') || home == "/" {
        return Err(format!("the home folder of {name} is {home}"));
    }
    let (owner, group) = (
        Some(rustix::fs::Uid::from_raw(uid)),
        Some(rustix::fs::Gid::from_raw(gid)),
    );
    let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::CLOEXEC;
    let home_fd = open(at(root, &home), flags, Mode::empty())
        .map_err(|e| format!("could not open {home}: {e}"))?;
    let mut changed = 0usize;
    let mut budget = MAX_ENTRIES;
    for rel in HOME_PATHS {
        if rel.is_empty() {
            let st = rustix::fs::fstat(&home_fd).map_err(|e| e.to_string())?;
            if st.st_uid == 0 {
                fchown(&home_fd, owner, group).map_err(|e| format!("{home}: {e}"))?;
                changed += 1;
            }
            continue;
        }
        // Walk to the folder that holds the last part, never through a link.
        let parts: Vec<&str> = rel.split('/').collect();
        let mut dir = match rustix::io::dup(&home_fd) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let mut ok = true;
        for part in &parts[..parts.len() - 1] {
            match rustix::fs::openat(&dir, *part, flags, Mode::empty()) {
                Ok(d) => dir = d,
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        let last = parts[parts.len() - 1];
        if !ok {
            continue;
        }
        let Ok(st) = statat(&dir, last, AtFlags::SYMLINK_NOFOLLOW) else {
            continue;
        };
        if st.st_uid != 0 {
            continue;
        }
        match rustix::fs::FileType::from_raw_mode(st.st_mode) {
            rustix::fs::FileType::Directory => {
                let sub = rustix::fs::openat(&dir, last, flags, Mode::empty())
                    .map_err(|e| format!("~/{rel}: {e}"))?;
                fchown(&sub, owner, group).map_err(|e| format!("~/{rel}: {e}"))?;
                changed += 1;
                changed += give_back(&sub, st.st_dev, owner, group, 0, &mut budget);
            }
            rustix::fs::FileType::RegularFile if st.st_nlink == 1 => {
                rustix::fs::chownat(&dir, last, owner, group, AtFlags::SYMLINK_NOFOLLOW)
                    .map_err(|e| format!("~/{rel}: {e}"))?;
                changed += 1;
            }
            _ => {}
        }
    }
    if changed == 0 {
        return Err("nothing in your home belongs to root".into());
    }
    Ok((
        format!("{changed} files and folders in {home} belong to {name} again"),
        None,
    ))
}

/// Gives what root owns inside an open folder back, on the same disk, never through a link.
fn give_back(
    dir: &rustix::fd::OwnedFd,
    dev: u64,
    owner: Option<rustix::fs::Uid>,
    group: Option<rustix::fs::Gid>,
    depth: usize,
    budget: &mut usize,
) -> usize {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags, chownat, openat, statat};
    if depth > 64 {
        return 0;
    }
    let Ok(mut entries) = rustix::fs::Dir::read_from(dir) else {
        return 0;
    };
    let mut changed = 0;
    while let Some(Ok(entry)) = entries.next() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let name = entry.file_name();
        let bytes = name.to_bytes();
        if bytes == b"." || bytes == b".." {
            continue;
        }
        let Ok(st) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
            continue;
        };
        if st.st_dev != dev {
            continue;
        }
        let ft = FileType::from_raw_mode(st.st_mode);
        match ft {
            FileType::Directory => {
                let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::CLOEXEC;
                let Ok(sub) = openat(dir, name, flags, Mode::empty()) else {
                    continue;
                };
                if st.st_uid == 0 && rustix::fs::fchown(&sub, owner, group).is_ok() {
                    changed += 1;
                }
                changed += give_back(&sub, dev, owner, group, depth + 1, budget);
            }
            // A file with one name only, and a link itself, never its target.
            FileType::RegularFile | FileType::Symlink
                if st.st_uid == 0 && (ft == FileType::Symlink || st.st_nlink == 1) =>
            {
                changed += usize::from(
                    chownat(dir, name, owner, group, AtFlags::SYMLINK_NOFOLLOW).is_ok(),
                );
            }
            _ => {}
        }
    }
    changed
}

/// The file's owner, for tests.
#[cfg(test)]
fn owner_of(p: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(p).unwrap().uid()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("deecure-repair-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let p = at(&dir, path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        dir
    }

    #[test]
    fn nofail_goes_on_one_line_only() {
        let fstab = "# /etc/fstab\nUUID=a / ext4 defaults 0 1\nUUID=b /mnt/usb ext4 defaults 0 2\n/swap.img none swap sw 0 0\n";
        let out = add_nofail(fstab, "/mnt/usb").unwrap();
        assert!(out.contains("UUID=b\t/mnt/usb\text4\tdefaults,nofail\t0\t2\n"));
        assert!(
            out.contains("UUID=a / ext4 defaults 0 1"),
            "other lines stay as they were"
        );
        assert!(add_nofail(&out, "/mnt/usb").is_err(), "already there");
        assert!(add_nofail(fstab, "/mnt/none").is_err());
        assert!(
            add_nofail("a /x ext4 rw 0 0\nb /x ext4 rw 0 0\n", "/x").is_err(),
            "two lines"
        );
        assert_eq!(
            add_nofail("UUID=c /m ext4\n", "/m").unwrap(),
            "UUID=c\t/m\text4\tdefaults,nofail\n"
        );
    }

    #[test]
    fn environment_and_hosts_get_ubuntus_lines() {
        let env = reset_environment(
            "export PATH=\"$PATH:/opt\"\nJAVA_HOME=$HOME/jdk\nLANG=en_IN\n# note\n",
        );
        assert!(env.starts_with(&format!("PATH=\"{DEFAULT_PATH}\"\n")));
        assert!(env.contains("# JAVA_HOME=$HOME/jdk   (turned off"));
        assert!(env.contains("\nLANG=en_IN\n"));
        assert!(env.contains("# note"));
        assert!(reset_environment("LANG=C\n").starts_with("PATH="));
        assert_eq!(
            add_hosts_name("::1 ip6-localhost\n", "box").unwrap(),
            "127.0.0.1\tlocalhost\n127.0.1.1\tbox\n::1 ip6-localhost\n"
        );
        assert!(add_hosts_name("127.0.0.1 localhost\n127.0.1.1 box\n", "box").is_err());
        assert!(is_hostname("my-laptop.local"));
        assert!(!is_hostname("-x") && !is_hostname("a b") && !is_hostname(""));
    }

    #[test]
    fn edits_keep_a_copy_that_the_undo_puts_back() {
        let r = root(
            "backup",
            &[("/etc/fstab", "UUID=b /mnt/usb ext4 defaults 0 2\n")],
        );
        let (_, undo) = apply(
            &Call::SetFstabNofail {
                target: "/mnt/usb".into(),
            },
            &r,
            1000,
        )
        .unwrap()
        .unwrap();
        assert!(
            std::fs::read_to_string(at(&r, "/etc/fstab"))
                .unwrap()
                .contains("nofail")
        );
        assert_eq!(
            undo,
            Some(Call::RestoreBackup {
                file: "/etc/fstab".into()
            })
        );
        apply(&undo.unwrap(), &r, 1000).unwrap().unwrap();
        assert_eq!(
            std::fs::read_to_string(at(&r, "/etc/fstab")).unwrap(),
            "UUID=b /mnt/usb ext4 defaults 0 2\n"
        );
        assert!(
            apply(&Call::SetFstabNofail { target: "/".into() }, &r, 1000)
                .unwrap()
                .is_err()
        );
        assert!(
            apply(
                &Call::RestoreBackup {
                    file: "/etc/shadow".into()
                },
                &r,
                1000
            )
            .unwrap()
            .is_err()
        );
    }

    #[test]
    fn dns_link_and_its_undo() {
        let r = root(
            "dns",
            &[
                ("/etc/resolv.conf", "# empty\n"),
                (
                    "/run/systemd/resolve/stub-resolv.conf",
                    "nameserver 127.0.0.53\n",
                ),
            ],
        );
        let (_, undo) = apply(&Call::ResetResolvConf, &r, 1000).unwrap().unwrap();
        assert_eq!(
            std::fs::read_link(at(&r, "/etc/resolv.conf")).unwrap(),
            Path::new(STUB)
        );
        apply(&undo.unwrap(), &r, 1000).unwrap().unwrap();
        assert_eq!(
            std::fs::read_to_string(at(&r, "/etc/resolv.conf")).unwrap(),
            "# empty\n"
        );
    }

    #[test]
    fn sources_turn_off_and_on_by_name_only() {
        let r = root(
            "apt",
            &[("/etc/apt/sources.list.d/m.list", "deb x jammy main\n")],
        );
        let (_, undo) = apply(
            &Call::SetAptSource {
                file: "m.list".into(),
                enabled: false,
            },
            &r,
            1000,
        )
        .unwrap()
        .unwrap();
        assert!(at(&r, "/etc/apt/sources.list.d/m.list.disabled").exists());
        assert_eq!(
            undo,
            Some(Call::SetAptSource {
                file: "m.list.disabled".into(),
                enabled: true
            })
        );
        apply(&undo.unwrap(), &r, 1000).unwrap().unwrap();
        assert!(at(&r, "/etc/apt/sources.list.d/m.list").exists());
        for bad in ["../../passwd", ".hidden.list", "x.conf", "-f.list"] {
            assert!(
                apply(
                    &Call::SetAptSource {
                        file: bad.into(),
                        enabled: false
                    },
                    &r,
                    1000
                )
                .unwrap()
                .is_err(),
                "{bad}"
            );
        }
        assert!(
            apply(
                &Call::SetSudoersFile {
                    file: "a.b".into(),
                    enabled: false
                },
                &r,
                1000
            )
            .unwrap()
            .is_err()
        );
    }

    #[test]
    fn home_repair_needs_a_persons_account() {
        let r = root(
            "home",
            &[(
                "/etc/passwd",
                "root:x:0:0::/root:/bin/bash\nkk:x:1000:1000::/home/kk:/bin/bash\n",
            )],
        );
        std::fs::create_dir_all(at(&r, "/home/kk/.config")).unwrap();
        assert!(
            apply(&Call::FixHomeOwnership, &r, 0).unwrap().is_err(),
            "never root"
        );
        assert!(
            apply(&Call::FixHomeOwnership, &r, 4242).unwrap().is_err(),
            "no such account"
        );
        // In a test nothing belongs to root, so there is nothing to give back.
        if owner_of(&at(&r, "/home/kk/.config")) != 0 {
            assert!(
                apply(&Call::FixHomeOwnership, &r, 1000)
                    .unwrap()
                    .unwrap_err()
                    .contains("nothing")
            );
        }
        assert!(
            apply(
                &Call::ResetPermissions {
                    path: "/home".into()
                },
                &r,
                1000
            )
            .unwrap()
            .is_err()
        );
    }
}
