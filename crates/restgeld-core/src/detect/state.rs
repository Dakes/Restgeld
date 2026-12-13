//! User decision, detection mode and the counting rule (recurrence-detection: Counting state, D4).

use serde::{Deserialize, Serialize};

/// What the user decided about a series. Kept apart from the detector status (certain, ended).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserDecision {
    #[default]
    None,
    Confirmed,
    Rejected,
}

/// Which group statistic the forecast uses ("Forecast uses"); default cautious.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstimateChoice {
    Average,
    #[default]
    Cautious,
}

impl EstimateChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            EstimateChoice::Average => "average",
            EstimateChoice::Cautious => "cautious",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "average" => Some(EstimateChoice::Average),
            "cautious" => Some(EstimateChoice::Cautious),
            _ => None,
        }
    }
}

impl UserDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            UserDecision::None => "none",
            UserDecision::Confirmed => "confirmed",
            UserDecision::Rejected => "rejected",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "none" => Some(UserDecision::None),
            "confirmed" => Some(UserDecision::Confirmed),
            "rejected" => Some(UserDecision::Rejected),
            _ => None,
        }
    }
}

/// Setting "Detected transactions".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionMode {
    /// "Automatic": series count from the confidence threshold on.
    #[default]
    Automatic,
    /// "Only after confirmation": only certain or confirmed series count.
    OnlyConfirmed,
}

/// Whether a series counts in the forecast: never when rejected (rejection wins over certainty)
/// or ended; otherwise when certain or confirmed, or in automatic mode when the confidence reaches
/// the threshold.
pub fn counts(
    certain: bool,
    ended: bool,
    decision: UserDecision,
    confidence: u8,
    mode: DetectionMode,
    threshold: u8,
) -> bool {
    if decision == UserDecision::Rejected || ended {
        return false;
    }
    certain || decision == UserDecision::Confirmed || (mode == DetectionMode::Automatic && confidence >= threshold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use DetectionMode::{Automatic, OnlyConfirmed};
    use UserDecision::{Confirmed, None, Rejected};

    #[test]
    fn strict_mode_needs_confirmation() {
        assert!(!counts(false, false, None, 92, OnlyConfirmed, 0));
        assert!(counts(false, false, Confirmed, 92, OnlyConfirmed, 0));
    }

    #[test]
    fn certain_counts_in_strict_mode() {
        assert!(counts(true, false, None, 100, OnlyConfirmed, 0));
    }

    #[test]
    fn rejecting_a_certain_series() {
        assert!(!counts(true, false, Rejected, 100, Automatic, 0));
        assert!(!counts(true, false, Rejected, 100, OnlyConfirmed, 0));
    }

    #[test]
    fn automatic_mode_uses_the_threshold() {
        assert!(counts(false, false, None, 0, Automatic, 0), "threshold 0 counts everything");
        assert!(counts(false, false, None, 70, Automatic, 70));
        assert!(!counts(false, false, None, 69, Automatic, 70));
        assert!(counts(false, false, Confirmed, 10, Automatic, 70));
    }

    #[test]
    fn ended_never_counts() {
        assert!(!counts(true, true, Confirmed, 100, Automatic, 0));
    }
}
