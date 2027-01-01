//! JSON tracing to stdout. Level filter comes from `RUST_LOG` (default `info`).

use tracing::Subscriber;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::ConfigError;

/// Read here, not by the binaries' `Config`, because the subscriber has to
/// exist before anything else can be logged.
const RUST_LOG: &str = "RUST_LOG";

/// Installs the JSON subscriber. An unparseable `RUST_LOG` is reported like
/// any other invalid environment variable; the subscriber is still installed
/// (with the `info` default) so the caller can log that error as JSON before
/// exiting.
pub fn init() -> Result<(), ConfigError> {
    let (filter, error) = match std::env::var(RUST_LOG) {
        Ok(raw) if !raw.trim().is_empty() => match EnvFilter::try_new(&raw) {
            Ok(filter) => (filter, None),
            Err(err) => (
                EnvFilter::new("info"),
                Some(ConfigError::Invalid {
                    key: RUST_LOG,
                    value: raw,
                    reason: err.to_string(),
                }),
            ),
        },
        _ => (EnvFilter::new("info"), None),
    };

    subscriber(filter, std::io::stdout).init();

    error.map_or(Ok(()), Err)
}

/// The JSON subscriber [`init`] installs, writing to `writer` (stdout in
/// the binary, a buffer in tests). An event shows the fields of the span it
/// is in, not those of the spans around that one.
pub fn subscriber<W>(filter: EnvFilter, writer: W) -> impl Subscriber + Send + Sync + 'static
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_current_span(true)
        .with_span_list(false)
        .with_target(true)
        .with_env_filter(filter)
        .with_writer(writer)
        .finish()
}
