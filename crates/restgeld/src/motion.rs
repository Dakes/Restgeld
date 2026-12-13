//! The only animation durations restgeld uses (design D8). Views must not invent their own:
//! a test scans the sources for `Duration::from_millis` outside this file.

use std::time::Duration;

/// Gap closing after a card left.
pub const COLLAPSE: Duration = Duration::from_millis(80);
/// Small state changes: fades, highlights.
pub const FAST: Duration = Duration::from_millis(120);
/// A card flying out sideways.
pub const FLY: Duration = Duration::from_millis(170);
/// Panels sliding in.
pub const MOVE: Duration = Duration::from_millis(200);
/// Data displays: chart draw-in, number count-up.
pub const CHART: Duration = Duration::from_millis(450);

/// Budget for animations answering a user action (app-shell: Snappy motion).
pub const ACTION_BUDGET: Duration = Duration::from_millis(250);
/// One frame at 60 Hz: the most a redraw (e.g. while scrolling) may take.
pub const FRAME_BUDGET: Duration = Duration::from_millis(16);
/// Budget for data displays.
pub const DATA_BUDGET: Duration = Duration::from_millis(500);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chained_action_animations_fit_the_budget() {
        assert!(FLY + COLLAPSE <= ACTION_BUDGET);
        assert!(MOVE <= ACTION_BUDGET);
        assert!(CHART <= DATA_BUDGET);
    }

    #[test]
    fn no_literal_durations_outside_motion() {
        let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut offenders = vec![];
        let mut stack = vec![std::path::PathBuf::from(src)];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("motion.rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    if text.contains("Duration::from_millis") || text.contains("Duration::from_secs") {
                        offenders.push(path);
                    }
                }
            }
        }
        assert!(offenders.is_empty(), "literal durations in {offenders:?}; use motion::*");
    }
}
