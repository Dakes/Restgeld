//! restgeld desktop application (GPUI). The binary in `main.rs` only parses arguments and starts it.

pub mod analysis;
pub mod app;
pub mod assets;
pub mod banking;
pub mod demo;
pub mod errors;
pub mod format;
pub mod i18n;
pub mod import;
pub mod issues;
pub mod logging;
pub mod motion;
pub mod screens;
pub mod scrollbar;
pub mod settings;
pub mod text_input;
pub mod theme;
pub mod ui;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_banks;
#[cfg(test)]
mod tests_currency;
#[cfg(test)]
mod tests_overview;
#[cfg(test)]
mod tests_planned;
#[cfg(test)]
mod tests_review;

rust_i18n::i18n!("locales", fallback = "de");
