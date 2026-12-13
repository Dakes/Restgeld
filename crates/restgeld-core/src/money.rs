//! Amounts of money as integer cents. Never floating point.

use std::{fmt, iter::Sum, ops};

use serde::{Deserialize, Serialize};

/// An amount in the smallest unit of its currency ("cents": euro cents, whole yen, Kuwaiti fils).
/// Negative values are debits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Money(i64);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MoneyError {
    #[error("empty amount")]
    Empty,
    #[error("invalid amount {0:?}")]
    Invalid(String),
    #[error("amount {0:?} has more decimal places than its currency")]
    TooManyDecimals(String),
    #[error("amount {0:?} is out of range")]
    Overflow(String),
}

impl Money {
    pub const ZERO: Money = Money(0);

    pub const fn from_cents(cents: i64) -> Self {
        Self(cents)
    }

    /// Whole units of a two-decimal currency such as the euro (`Money::euros(1000)` =
    /// 1.000,00 €), for tests and the demo.
    pub const fn euros(euros: i64) -> Self {
        Self(euros * 100)
    }

    pub const fn cents(self) -> i64 {
        self.0
    }

    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub const fn abs(self) -> Self {
        Self(self.0.abs())
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }

    /// Rounds towards negative infinity to a multiple of `step` cents
    /// (e.g. `floor_to(1000)` floors euro cents to whole 10 €).
    pub fn floor_to(self, step: i64) -> Self {
        assert!(step > 0, "step must be positive");
        Self(self.0.div_euclid(step) * step)
    }

    /// Parses a decimal string with `.` as separator, as found in ISO 20022 files, into the
    /// smallest unit of a currency with `decimals` digits: `"85"`, `"85.5"`, `"-1234.50"`, `"+3"`.
    /// Digits beyond `decimals` must be zeros (`"1500.00"` yen), so nothing is ever rounded.
    /// Exact: no floating point is involved.
    pub fn parse_decimal(input: &str, decimals: u32) -> Result<Self, MoneyError> {
        let s = input.trim();
        if s.is_empty() {
            return Err(MoneyError::Empty);
        }
        let (negative, digits) = match s.as_bytes()[0] {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
        let valid = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || !valid(whole) || !valid(frac) || (digits.contains('.') && frac.is_empty()) {
            return Err(MoneyError::Invalid(input.to_owned()));
        }
        let places = usize::try_from(decimals).unwrap_or(usize::MAX);
        let (kept, rest) = frac.split_at(frac.len().min(places));
        if rest.bytes().any(|b| b != b'0') {
            return Err(MoneyError::TooManyDecimals(input.to_owned()));
        }
        let overflow = || MoneyError::Overflow(input.to_owned());
        let whole: i64 = whole.parse().map_err(|_| overflow())?;
        let unit = 10_i64.checked_pow(decimals).ok_or_else(overflow)?;
        // "5" of a two-decimal currency is 50 cents: pad the kept digits to `decimals`.
        let missing = decimals - u32::try_from(kept.len()).map_err(|_| overflow())?;
        let pad = 10_i64.checked_pow(missing).ok_or_else(overflow)?;
        let frac_units: i64 = if kept.is_empty() { 0 } else { kept.parse::<i64>().map_err(|_| overflow())? * pad };
        let cents = whole.checked_mul(unit).and_then(|c| c.checked_add(frac_units)).ok_or_else(overflow)?;
        Ok(Self(if negative { -cents } else { cents }))
    }
}

impl ops::Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money(self.0 + rhs.0)
    }
}

impl ops::AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        self.0 += rhs.0;
    }
}

impl ops::Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money(self.0 - rhs.0)
    }
}

impl ops::SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        self.0 -= rhs.0;
    }
}

impl ops::Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        iter.fold(Money::ZERO, |a, b| a + b)
    }
}

/// Plain machine format with two decimals (`-1234.50`), for debugging only; it ignores the
/// currency. User-facing formatting lives in the app's `format` module.
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:02}", abs / 100, abs % 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two decimals, as for the euro.
    fn cents(s: &str) -> Result<Money, MoneyError> {
        Money::parse_decimal(s, 2)
    }

    #[test]
    fn parses_exact_decimals() {
        assert_eq!(cents("85").unwrap().cents(), 8500);
        assert_eq!(cents("85.5").unwrap().cents(), 8550);
        assert_eq!(cents("10.99").unwrap().cents(), 1099);
        assert_eq!(cents(" 0.01 ").unwrap().cents(), 1);
        assert_eq!(cents("+3").unwrap().cents(), 300);
    }

    #[test]
    fn parses_negative_values() {
        assert_eq!(cents("-1234.50").unwrap().cents(), -123_450);
        assert_eq!(cents("-0.07").unwrap().cents(), -7);
    }

    #[test]
    fn no_float_rounding() {
        // 0.1 + 0.2 style traps: exact in cents.
        let sum = cents("0.10").unwrap() + cents("0.20").unwrap();
        assert_eq!(sum, cents("0.30").unwrap());
        assert_eq!(cents("4.35").unwrap().cents(), 435);
    }

    #[test]
    fn rejects_invalid_input() {
        assert_eq!(cents(""), Err(MoneyError::Empty));
        for bad in ["abc", "1,50", "1.", ".5", "--1", "1.2.3", "1e3", "-"] {
            assert!(matches!(cents(bad), Err(MoneyError::Invalid(_))), "{bad}");
        }
        assert!(matches!(cents("1.234"), Err(MoneyError::TooManyDecimals(_))));
    }

    #[test]
    fn follows_the_decimals_of_the_currency() {
        // Yen: no decimals, but trailing zeros change nothing.
        assert_eq!(Money::parse_decimal("1500", 0).unwrap().cents(), 1500);
        assert_eq!(Money::parse_decimal("1500.00", 0).unwrap().cents(), 1500);
        assert!(matches!(Money::parse_decimal("12.5", 0), Err(MoneyError::TooManyDecimals(_))));
        // Kuwaiti dinar: three decimals.
        assert_eq!(Money::parse_decimal("1.234", 3).unwrap().cents(), 1234);
        assert_eq!(Money::parse_decimal("-1234.5", 3).unwrap().cents(), -1_234_500);
        assert_eq!(cents("85.500").unwrap().cents(), 8550, "a zero past the cents is fine");
        assert!(matches!(cents("85.501"), Err(MoneyError::TooManyDecimals(_))));
    }

    #[test]
    fn detects_overflow() {
        // i64::MAX cents is exactly 92233720368547758.07 euros: the next cent overflows.
        assert_eq!(cents("92233720368547758.07").unwrap().cents(), i64::MAX);
        assert!(matches!(cents("92233720368547758.08"), Err(MoneyError::Overflow(_))));
        assert!(matches!(cents("999999999999999999999"), Err(MoneyError::Overflow(_))));
        assert_eq!(Money::parse_decimal("9223372036854775807", 0).unwrap().cents(), i64::MAX);
        assert!(matches!(Money::parse_decimal("9223372036854775.808", 3), Err(MoneyError::Overflow(_))));
        assert_eq!(Money::from_cents(i64::MAX).checked_add(Money::from_cents(1)), None);
    }

    #[test]
    fn floors_to_steps() {
        assert_eq!(Money::from_cents(235_900).floor_to(1000), Money::euros(2350));
        assert_eq!(Money::from_cents(-1).floor_to(1000), Money::euros(-10));
    }

    #[test]
    fn displays_machine_format() {
        assert_eq!(Money::from_cents(-123_450).to_string(), "-1234.50");
        assert_eq!(Money::from_cents(7).to_string(), "0.07");
    }
}
