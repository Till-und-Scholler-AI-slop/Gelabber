//! What the app writes to `gelabber.log`: warnings, with "Ausführliches
//! Log" (GEL-190) also the debug lines of Gelabber's own crates, until the
//! app ends. `RUST_LOG` decides both when it is set.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Context, Id};
use tracing_subscriber::{EnvFilter, Registry, reload};

const QUIET: &str = "warn";
/// A target counts by how it starts: `gelabber` is every crate of the app.
const VERBOSE: &str = "warn,gelabber=debug";

pub struct Log {
    dir: PathBuf,
    filter: reload::Handle<EnvFilter, Registry>,
    from_env: bool,
    verbose: AtomicBool,
}

impl Log {
    /// The log in `dir` and its filter, which the subscriber takes.
    /// `rust_log` is the environment's filter, if there is one.
    pub fn new(
        dir: PathBuf,
        rust_log: Option<EnvFilter>,
    ) -> (Self, reload::Layer<EnvFilter, Registry>) {
        let from_env = rust_log.is_some();
        let (layer, filter) = reload::Layer::new(rust_log.unwrap_or_else(|| EnvFilter::new(QUIET)));
        let log = Self {
            dir,
            filter,
            from_env,
            verbose: AtomicBool::new(false),
        };
        (log, layer)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `RUST_LOG` is set, so [`Self::set_verbose`] changes nothing.
    pub fn from_env(&self) -> bool {
        self.from_env
    }

    pub fn verbose(&self) -> bool {
        self.verbose.load(Ordering::Relaxed)
    }

    pub fn set_verbose(&self, on: bool) {
        if self.from_env {
            return;
        }
        match self
            .filter
            .reload(EnvFilter::new(if on { VERBOSE } else { QUIET }))
        {
            Ok(()) => self.verbose.store(on, Ordering::Relaxed),
            Err(e) => tracing::warn!("log filter: {e}"),
        }
    }
}

fn id() -> Id {
    Id::unique("gelabber-log")
}

/// Offers `log` in Settings › App.
pub fn show(ctx: &Context, log: Log) {
    ctx.data_mut(|d| d.insert_temp(id(), Arc::new(log)));
}

/// `None` where no log file is written (parity runs, tests).
pub fn of(ctx: &Context) -> Option<Arc<Log>> {
    ctx.data(|d| d.get_temp(id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::Mutex;
    use tracing_subscriber::prelude::*;

    #[derive(Clone, Default)]
    struct Lines(Arc<Mutex<Vec<u8>>>);

    impl Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Lines {
        fn written(&self) -> Vec<String> {
            self.0.lock().unwrap().clear();
            tracing::warn!(target: "gelabber_call::media", "own warning");
            tracing::debug!(target: "gelabber_call::media", "own detail");
            tracing::debug!(target: "gelabber", "own detail");
            tracing::warn!(target: "wgpu_core", "other warning");
            tracing::info!(target: "wgpu_core", "other detail");
            let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
            text.lines().map(|l| l.trim().to_owned()).collect()
        }
    }

    fn logging(rust_log: Option<&str>, test: impl FnOnce(&Log, &Lines)) {
        let lines = Lines::default();
        let (log, filter) = Log::new(PathBuf::new(), rust_log.map(EnvFilter::new));
        let writer = lines.clone();
        let subscriber = tracing_subscriber::registry().with(filter).with(
            tracing_subscriber::fmt::layer()
                .without_time()
                .with_level(false)
                .with_target(false)
                .with_ansi(false)
                .with_writer(move || writer.clone()),
        );
        tracing::subscriber::with_default(subscriber, || test(&log, &lines));
    }

    #[test]
    fn the_verbose_log_adds_gelabbers_own_details_only() {
        logging(None, |log, lines| {
            assert_eq!(lines.written(), ["own warning", "other warning"]);
            log.set_verbose(true);
            assert!(log.verbose());
            assert_eq!(
                lines.written(),
                ["own warning", "own detail", "own detail", "other warning"]
            );
            log.set_verbose(false);
            assert_eq!(lines.written(), ["own warning", "other warning"]);
        });
    }

    #[test]
    fn rust_log_wins_over_the_switch() {
        logging(Some("wgpu_core=info"), |log, lines| {
            log.set_verbose(true);
            assert!(!log.verbose());
            assert_eq!(lines.written(), ["other warning", "other detail"]);
        });
    }
}
