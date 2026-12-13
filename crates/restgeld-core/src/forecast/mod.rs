//! Balance forecast and planned entries (add-balance-forecast).
//!
//! No IO and no GUI: [`planned`] holds the planned-entry model (validation, overdue rule, match
//! suggestions), [`engine`] the day-by-day simulation and the overview numbers.

pub mod engine;
pub mod planned;

pub use engine::{
    DEFAULT_BUFFER, DEFAULT_SETTLEMENT_DAY, DayPoint, EventKind, Forecast, ForecastAccount, ForecastEvent,
    ForecastInput, ForecastSettings, Horizon, RecurringInput, Scenario, ScenarioAmounts, UnassignedBaseline, forecast,
    horizon_end, start_point, unassigned_baseline,
};
pub use planned::{
    Cadence, EntryError, PlannedEntry, PlannedId, PlannedKind, PlannedStatus, is_overdue, match_candidates,
    recurring_dates,
};
