//! Upcoming occurrences (recurrence-detection: Next occurrence).

use chrono::{Datelike, Days, NaiveDate};

use super::cadence::{Anchor, anchor_date, month_index, nth_after};
use super::{DetectedSeries, SeriesKind};

/// Expected booking dates of `series` within `from..=to`, all after `data_date`. Whether the series
/// counts is decided separately ([`super::counts`]); ended series have none.
///
/// Fixed series: the cadence's anchor days after the last occurrence. An expected date on or
/// before the data date that has not been booked stays pending while the data date is within the
/// cadence tolerance of it and is then expected on `data_date + 1`; later it is dropped as missed.
/// Groups: once per period after the data date, on the typical weekday (weekly) or the typical day
/// of month (monthly).
pub fn upcoming(series: &DetectedSeries, from: NaiveDate, to: NaiveDate, data_date: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    if series.ended || to < from {
        return out;
    }
    let Some(tomorrow) = data_date.succ_opt() else { return out };
    let start = from.max(tomorrow);
    match series.kind {
        SeriesKind::Fixed { .. } => {
            let tolerance = series.cadence.tolerance_days();
            for k in 1.. {
                let expected = nth_after(series.cadence, series.anchor, series.last_date, k);
                if expected > to {
                    break;
                }
                let date = if expected > data_date {
                    expected
                } else if (data_date - expected).num_days() <= tolerance {
                    tomorrow
                } else {
                    continue;
                };
                if date >= start && out.last().is_none_or(|&last| date > last) {
                    out.push(date);
                }
            }
        }
        SeriesKind::Group { .. } => match series.anchor {
            Anchor::Weekday(weekday) => {
                let offset = (7 + weekday.num_days_from_monday() - start.weekday().num_days_from_monday()) % 7;
                let mut date = start + Days::new(u64::from(offset));
                while date <= to {
                    out.push(date);
                    date = date + Days::new(7);
                }
            }
            anchor => {
                for index in month_index(start)..=month_index(to) {
                    let date = anchor_date(index, anchor);
                    if date >= start && date <= to {
                        out.push(date);
                    }
                }
            }
        },
    }
    out
}
