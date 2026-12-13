//! User-facing number and date formatting (app-shell: Locale-aware formatting).

use chrono::{Datelike, NaiveDate};
use restgeld_core::{Currency, Money};

use crate::i18n::Language;

const MINUS: char = '\u{2212}';
/// Groups thousands in both languages, so "." and "," only ever mark decimals (currency:
/// Amounts in the currency). U+00A0, not the narrow U+202F: the UI font has no U+202F.
pub const GROUP: char = '\u{a0}';

fn group(mut n: u64) -> String {
    let mut parts = vec![];
    loop {
        if n < 1000 {
            parts.push(n.to_string());
            break;
        }
        parts.push(format!("{:03}", n % 1000));
        n /= 1000;
    }
    parts.reverse();
    parts.join(&GROUP.to_string())
}

pub fn decimal_mark(lang: Language) -> char {
    match lang {
        Language::De => ',',
        Language::En => '.',
    }
}

/// German puts the symbol after the number, English before it (currency: Amounts in the
/// currency): `1 234 ¥`, `¥1 234`, `CHF 1 234.50`.
fn with_symbol(negative: bool, number: &str, currency: Currency, lang: Language) -> String {
    let sign = if negative { MINUS.to_string() } else { String::new() };
    let symbol = currency.symbol();
    match lang {
        Language::De => format!("{sign}{number} {symbol}"),
        Language::En if symbol.ends_with(|c: char| c.is_alphabetic() || c == '.') => {
            format!("{sign}{symbol} {number}")
        }
        Language::En => format!("{sign}{symbol}{number}"),
    }
}

/// `−1 234,50 €` (de) or `−€1 234.50` (en), with the currency's symbol and decimals.
pub fn money(m: Money, currency: Currency, lang: Language) -> String {
    let abs = m.cents().unsigned_abs();
    let unit = currency.unit().unsigned_abs();
    let mut number = group(abs / unit);
    if currency.decimals() > 0 {
        let width = currency.decimals() as usize;
        number = format!("{number}{}{:0width$}", decimal_mark(lang), abs % unit);
    }
    with_symbol(m.is_negative(), &number, currency, lang)
}

/// Whole units, rounded half away from zero: `2 350 €` / `€2 350`.
pub fn money_whole(m: Money, currency: Currency, lang: Language) -> String {
    let unit = currency.unit().unsigned_abs();
    let whole = (m.cents().unsigned_abs() + unit / 2) / unit;
    with_symbol(m.is_negative() && whole > 0, &group(whole), currency, lang)
}

const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_DE_SHORT: [&str; 12] =
    ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"];
const MONTHS_EN_SHORT: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn month_name(month0: usize, lang: Language) -> &'static str {
    match lang {
        Language::De => MONTHS_DE[month0],
        Language::En => MONTHS_EN[month0],
    }
}

pub fn month_short(month0: usize, lang: Language) -> &'static str {
    match lang {
        Language::De => MONTHS_DE_SHORT[month0],
        Language::En => MONTHS_EN_SHORT[month0],
    }
}

/// `9. Dez 2026` / `9 Dec 2026`.
pub fn date(d: NaiveDate, lang: Language) -> String {
    let m = month_short(d.month0() as usize, lang);
    match lang {
        Language::De => format!("{}. {m} {}", d.day(), d.year()),
        Language::En => format!("{} {m} {}", d.day(), d.year()),
    }
}

/// `9. Dez` / `9 Dec` (for short lists within the current year).
pub fn day_month(d: NaiveDate, lang: Language) -> String {
    let m = month_short(d.month0() as usize, lang);
    match lang {
        Language::De => format!("{}. {m}", d.day()),
        Language::En => format!("{} {m}", d.day()),
    }
}

/// `Dezember 2027` / `December 2027`.
pub fn month_year(d: NaiveDate, lang: Language) -> String {
    format!("{} {}", month_name(d.month0() as usize, lang), d.year())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EUR: Currency = Currency::EUR;

    fn cur(code: &str) -> Currency {
        Currency::from_code(code).unwrap()
    }

    // app-shell: Locale-aware formatting / German amount, English amount
    #[test]
    fn german_amounts() {
        assert_eq!(money(Money::from_cents(-123_450), EUR, Language::De), "−1\u{a0}234,50 €");
        assert_eq!(money(Money::from_cents(7), EUR, Language::De), "0,07 €");
        assert_eq!(money(Money::from_cents(99_999), EUR, Language::De), "999,99 €");
        assert_eq!(money(Money::from_cents(123_456_789), EUR, Language::De), "1\u{a0}234\u{a0}567,89 €");
    }

    #[test]
    fn english_amounts() {
        assert_eq!(money(Money::from_cents(-123_450), EUR, Language::En), "−€1\u{a0}234.50");
        assert_eq!(money(Money::from_cents(100_000), EUR, Language::En), "€1\u{a0}000.00");
    }

    #[test]
    fn whole_euros() {
        assert_eq!(money_whole(Money::euros(2350), EUR, Language::De), "2\u{a0}350 €");
        assert_eq!(money_whole(Money::euros(2350), EUR, Language::En), "€2\u{a0}350");
        assert_eq!(money_whole(Money::from_cents(-8_449), EUR, Language::De), "−84 €");
        assert_eq!(money_whole(Money::from_cents(-8_450), EUR, Language::En), "−€85");
        assert_eq!(money_whole(Money::from_cents(-40), EUR, Language::De), "0 €");
    }

    // currency: Amounts in the currency / Yen in German, Kuwaiti dinar in English
    #[test]
    fn other_currencies() {
        assert_eq!(money(Money::from_cents(-1234), cur("JPY"), Language::De), "−1\u{a0}234 ¥");
        assert_eq!(money(Money::from_cents(-1234), cur("JPY"), Language::En), "−¥1\u{a0}234");
        assert_eq!(money(Money::from_cents(1_234_500), cur("KWD"), Language::En), "KWD 1\u{a0}234.500");
        assert_eq!(money(Money::from_cents(1_234_500), cur("KWD"), Language::De), "1\u{a0}234,500 KWD");
        assert_eq!(money(Money::from_cents(-123_450), cur("CHF"), Language::En), "−CHF 1\u{a0}234.50");
        assert_eq!(money(Money::from_cents(123_450), cur("DKK"), Language::En), "kr. 1\u{a0}234.50");
        assert_eq!(money(Money::from_cents(123_450), cur("BRL"), Language::En), "R$1\u{a0}234.50");
        assert_eq!(money_whole(Money::from_cents(1_234_500), cur("KWD"), Language::De), "1\u{a0}235 KWD");
        assert_eq!(money_whole(Money::from_cents(-1499), cur("JPY"), Language::De), "−1\u{a0}499 ¥");
    }

    /// Whatever the app shows, typing it back gives the same amount (currency: Typing amounts).
    #[test]
    fn shown_amounts_read_back() {
        use crate::screens::accounts::parse_amount;
        for code in ["EUR", "JPY", "KWD", "CHF", "DKK", "BRL"] {
            for cents in [0, 7, -1234, 99_999, 1_234_500, -123_456_789] {
                for lang in [Language::De, Language::En] {
                    let m = Money::from_cents(cents);
                    let shown = money(m, cur(code), lang);
                    assert_eq!(parse_amount(&shown, cur(code)), Some(m), "{shown}");
                }
            }
        }
    }

    #[test]
    fn dates() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        assert_eq!(date(d, Language::De), "9. Dez 2026");
        assert_eq!(date(d, Language::En), "9 Dec 2026");
        assert_eq!(day_month(d, Language::De), "9. Dez");
        assert_eq!(month_year(d, Language::De), "Dezember 2026");
        assert_eq!(month_year(d, Language::En), "December 2026");
    }
}
