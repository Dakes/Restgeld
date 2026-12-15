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

/// How long the demo's invented bank takes per answer, so its steps can be followed on screen.
pub const DEMO_BANK_ANSWER: Duration = Duration::from_millis(600);
/// How long the demo's bank asks to wait between two polls of an approval in the app.
pub const DEMO_APPROVAL_WAIT: Duration = Duration::from_secs(2);

/// One frame of the flicker code at `per_second` frames a second. A TAN generator reads it, so it
/// is functional motion outside the budgets below (add-fints-sync, design D10).
pub fn flicker_frame(per_second: u32) -> Duration {
    Duration::from_millis(1000 / u64::from(per_second.max(1)))
}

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
                // Test files set the wait times of the scripted bank, which are no animations.
                let test_file = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("tests"));
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("motion.rs") && !test_file {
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
