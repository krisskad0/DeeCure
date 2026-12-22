// SPDX-License-Identifier: Apache-2.0

//! The live output of a fix step: the lines a command prints while it runs, and apt's
//! progress. The helper sends the raw lines; the window turns them into [`Output`].

use serde::Serialize;

/// The longest line kept. A longer line is cut, so one runaway line cannot fill the window.
pub const MAX_LINE: usize = 2000;

/// One piece of live output.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Output {
    /// A line the command printed.
    Line {
        /// The line, without its line break.
        text: String,
    },
    /// How far apt is.
    Progress {
        /// `download` or `install`.
        phase: String,
        /// 0 to 100, for this phase.
        percent: f32,
        /// What apt does now, such as "Unpacking curl".
        text: String,
    },
}

/// Turns one raw line into output: apt's status lines become progress, the rest stay lines.
pub fn classify(line: &str) -> Output {
    match apt_status(line) {
        Some((phase, percent, text)) => Output::Progress {
            phase: phase.to_owned(),
            percent,
            text,
        },
        None => Output::Line {
            text: line.to_owned(),
        },
    }
}

/// Reads one of apt's `APT::Status-Fd` lines: `dlstatus:<n>:<percent>:<text>` while it
/// downloads, `pmstatus:<package>:<percent>:<text>` while dpkg works. Other lines give `None`.
pub fn apt_status(line: &str) -> Option<(&'static str, f32, String)> {
    let mut parts = line.splitn(4, ':');
    let phase = match parts.next()? {
        "dlstatus" => "download",
        "pmstatus" => "install",
        _ => return None,
    };
    let _item = parts.next()?;
    let percent: f32 = parts.next()?.trim().parse().ok()?;
    let text = parts.next().unwrap_or("").trim().to_owned();
    percent
        .is_finite()
        .then_some((phase, percent.clamp(0.0, 100.0), text))
}

/// True for the lines `APT::Status-Fd` adds (including its error and question lines), which
/// are for the progress bar, not for the step's message.
pub fn is_apt_status(line: &str) -> bool {
    [
        "dlstatus:",
        "pmstatus:",
        "pmerror:",
        "pmconffile:",
        "media-change:",
    ]
    .iter()
    .any(|p| line.starts_with(p))
}

/// Cuts a line to [`MAX_LINE`] characters.
pub fn clip(line: &str) -> String {
    match line.char_indices().nth(MAX_LINE) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

/// Splits a stream of bytes into lines as they arrive. A line ends at `\n` or `\r` (progress
/// bars redraw with `\r`), and empty lines are left out.
#[derive(Debug, Default)]
pub struct Lines {
    partial: Vec<u8>,
}

impl Lines {
    /// Takes the next bytes and returns every line they finish.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        for &b in bytes {
            if b == b'\n' || b == b'\r' {
                self.take(&mut out);
            } else {
                self.partial.push(b);
            }
        }
        out
    }

    /// The last line, when the stream ended without a line break.
    pub fn finish(&mut self) -> Option<String> {
        let mut out = Vec::new();
        self.take(&mut out);
        out.pop()
    }

    fn take(&mut self, out: &mut Vec<String>) {
        let line = String::from_utf8_lossy(&self.partial).trim_end().to_owned();
        self.partial.clear();
        if !line.trim().is_empty() {
            out.push(clip(&line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_apt_status_lines() {
        assert_eq!(
            apt_status("dlstatus:1:12.5:Retrieving file 1 of 3"),
            Some(("download", 12.5, "Retrieving file 1 of 3".into()))
        );
        assert_eq!(
            apt_status("pmstatus:curl:45.4545:Unpacking curl (amd64): new"),
            Some(("install", 45.4545, "Unpacking curl (amd64): new".into()))
        );
        assert_eq!(apt_status("pmstatus:x:300:t").map(|s| s.1), Some(100.0));
        assert_eq!(apt_status("pmstatus:x:NaN:t"), None);
        assert_eq!(apt_status("Unpacking curl ..."), None);
        assert_eq!(apt_status("pmstatus:x"), None);
        assert!(is_apt_status("pmerror:/var/cache/x.deb:50:failed"));
        assert!(!is_apt_status("Setting up curl"));
    }

    #[test]
    fn classifies_lines() {
        assert_eq!(
            classify("Setting up curl"),
            Output::Line {
                text: "Setting up curl".into()
            }
        );
        assert!(matches!(
            classify("dlstatus:2:50:Retrieving file 2 of 4"),
            Output::Progress { percent, .. } if percent == 50.0
        ));
    }

    #[test]
    fn splits_lines_as_bytes_arrive() {
        let mut l = Lines::default();
        assert_eq!(l.feed(b"Read"), Vec::<String>::new());
        assert_eq!(
            l.feed(b"ing lists\nDone\n\n"),
            vec!["Reading lists", "Done"]
        );
        assert_eq!(l.feed(b"10%\r20%\r"), vec!["10%", "20%"]);
        assert_eq!(l.feed(b"last  "), Vec::<String>::new());
        assert_eq!(l.finish(), Some("last".into()));
        assert_eq!(l.finish(), None);
        assert_eq!(l.feed(b"\xff ok\n"), vec!["\u{fffd} ok"]);
    }

    #[test]
    fn cuts_long_lines() {
        let long = "é".repeat(MAX_LINE + 5);
        let cut = clip(&long);
        assert_eq!(cut.chars().count(), MAX_LINE + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(clip("short"), "short");
    }

    #[test]
    fn output_is_tagged_json() {
        let v = serde_json::to_value(Output::Progress {
            phase: "install".into(),
            percent: 50.0,
            text: "Unpacking".into(),
        })
        .unwrap_or_default();
        assert_eq!(v["kind"], "progress");
        assert_eq!(v["phase"], "install");
    }
}
