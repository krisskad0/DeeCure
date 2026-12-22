// SPDX-License-Identifier: Apache-2.0

//! Live output for the window that asked. While a `Run` call works on its thread, the lines
//! its commands print go to that call's channel, and `main.rs` sends them as `Output` signals
//! to the caller only. Without a channel (automatic updates, tests) nothing is sent.

use std::cell::RefCell;
use std::io::Read;

use deecure_core::output::{Lines, clip, is_apt_status};
use tokio::sync::mpsc::UnboundedSender;

thread_local! {
    static SINK: RefCell<Option<UnboundedSender<String>>> = const { RefCell::new(None) };
}

/// Sends this thread's output to `tx` until the guard is dropped.
pub struct Attached(());

/// Starts sending this thread's output to `tx`.
pub fn attach(tx: UnboundedSender<String>) -> Attached {
    SINK.with(|s| *s.borrow_mut() = Some(tx));
    Attached(())
}

impl Drop for Attached {
    fn drop(&mut self) {
        // Dropping the sender ends the channel, so `main.rs` knows every line was sent.
        SINK.with(|s| s.borrow_mut().take());
    }
}

/// The channel of this thread, if a window listens.
pub fn sink() -> Option<UnboundedSender<String>> {
    SINK.with(|s| s.borrow().clone())
}

/// Sends one line of DeeCure's own, such as "Downloading …".
pub fn say(line: &str) {
    if let Some(tx) = sink() {
        let _ = tx.send(clip(line));
    }
}

/// Reads a pipe to its end. Each line goes to `tx` as it comes; the text is returned without
/// apt's status lines, which are only for the progress bar.
pub fn read_pipe(pipe: Option<impl Read>, tx: Option<&UnboundedSender<String>>) -> String {
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let mut lines = Lines::default();
    let mut text = Vec::new();
    let mut keep = |line: String| {
        if let Some(tx) = tx {
            let _ = tx.send(line.clone());
        }
        if !is_apt_status(&line) {
            text.push(line);
        }
    };
    let mut buf = [0u8; 4096];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => lines.feed(&buf[..n]).into_iter().for_each(&mut keep),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    if let Some(line) = lines.finish() {
        keep(line);
    }
    text.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lines_and_sends_them() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let input: &[u8] = b"Reading package lists\npmstatus:curl:50:Unpacking curl\nDone";
        let text = read_pipe(Some(input), Some(&tx));
        assert_eq!(text, "Reading package lists\nDone");
        let mut sent = Vec::new();
        while let Ok(line) = rx.try_recv() {
            sent.push(line);
        }
        assert_eq!(
            sent,
            [
                "Reading package lists",
                "pmstatus:curl:50:Unpacking curl",
                "Done"
            ]
        );
        assert_eq!(read_pipe(None::<&[u8]>, None), "");
    }

    #[test]
    fn a_thread_sends_only_while_attached() {
        say("nobody listens");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        {
            let _guard = attach(tx);
            assert!(sink().is_some());
            say("Downloading");
        }
        assert!(sink().is_none());
        assert_eq!(rx.try_recv().ok().as_deref(), Some("Downloading"));
        // The guard dropped the last sender: the channel is closed.
        assert!(rx.try_recv().is_err());
        assert!(rx.is_closed());
    }
}
