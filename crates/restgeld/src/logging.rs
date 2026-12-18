//! The app's logger: `RUST_LOG` or warnings on stderr, without the `FinTS` library's records.
//!
//! That library logs return-code texts of the bank and masked messages, which can hold names or
//! account data (add-fints-sync, design D11). Its records are dropped here whatever `RUST_LOG`
//! asks for; what the bank says goes to the UI only.

use log::{Log, Metadata, Record};

/// Drops every record of the `FinTS` library, also from its submodules.
struct WithoutLibrary<L>(L);

impl<L: Log> Log for WithoutLibrary<L> {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        !metadata.target().starts_with(restgeld_fints::LIBRARY_LOG_TARGET) && self.0.enabled(metadata)
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            self.0.log(record);
        }
    }

    fn flush(&self) {
        self.0.flush();
    }
}

/// Installs the logger. Call once at start.
pub fn init() {
    let logger = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).build();
    let level = logger.filter();
    if log::set_boxed_logger(Box::new(WithoutLibrary(logger))).is_ok() {
        log::set_max_level(level);
    }
}

#[cfg(test)]
mod tests {
    use log::{Level, Log, Metadata};

    use super::WithoutLibrary;

    #[test]
    fn no_library_records_reach_the_log() {
        // The most detailed level, asked for the library by name: still nothing of it.
        let filters = "trace,fints_client=trace,fints_client::protocol=trace";
        let logger = WithoutLibrary(env_logger::Builder::new().parse_filters(filters).build());
        let enabled = |target: &str, level| logger.enabled(&Metadata::builder().target(target).level(level).build());
        for target in ["fints_client", "fints_client::protocol", "fints_client::exchange"] {
            for level in [Level::Error, Level::Warn, Level::Info, Level::Debug, Level::Trace] {
                assert!(!enabled(target, level), "{target} at {level}");
            }
        }
        assert!(enabled("restgeld", Level::Info));
        assert!(enabled("restgeld_fints::adapter", Level::Trace));
    }
}
