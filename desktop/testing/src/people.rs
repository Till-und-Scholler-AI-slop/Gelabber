//! Headless Chromium people for the tests against the seeded stack
//! (web/scripts/parity).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// This tree's web/scripts/parity, where the seed writes its fixture.
pub fn parity_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/scripts/parity")
}

/// The folder of the call.mjs that drives the web client the stack serves:
/// GELABBER_PARITY_CALL_DIR for the previous minor's release, whose own
/// call.mjs knows its client (desktop/live-stack.sh), else this tree's.
fn call_dir() -> PathBuf {
    std::env::var_os("GELABBER_PARITY_CALL_DIR").map_or_else(parity_dir, PathBuf::from)
}

/// People in a voice channel through call.mjs, ended with SIGTERM so the
/// browsers leave cleanly.
pub struct People(std::process::Child);

impl People {
    /// Starts them in `spec` (a channel, then `name:options` with commas)
    /// and returns once all are in the call.
    pub fn start(spec: &[&str]) -> Self {
        let mut child = std::process::Command::new("node")
            .current_dir(call_dir().join("../.."))
            .arg(call_dir().join("call.mjs"))
            .env("GELABBER_PARITY_FIXTURE", parity_dir().join("fixture.json"))
            .args(spec)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("node call.mjs");
        let out = child.stdout.take().expect("stdout");
        let mut lines = BufReader::new(out).lines();
        loop {
            // call.mjs ending first means someone did not get into the call.
            let line = lines
                .next()
                .expect("call.mjs ended before everyone was in the call")
                .expect("call.mjs output");
            eprintln!("call.mjs: {line}");
            if line.contains("in the call") {
                break;
            }
        }
        Self(child)
    }
}

impl Drop for People {
    fn drop(&mut self) {
        let _ = std::process::Command::new("kill")
            .arg(self.0.id().to_string())
            .status();
        let _ = self.0.wait();
    }
}
