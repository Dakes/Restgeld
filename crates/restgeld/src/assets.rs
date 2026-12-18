//! Embedded assets: icons (SVG, tinted by text colour) and the UI font.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

/// Icon bodies on a 24×24 grid (stroke icons from the mockup).
const ICONS: &[(&str, &str, f32)] = &[
    ("overview", r#"<path d="M3 17l5-5 4 3 8-9"/><path d="M3 21h18"/>"#, 1.8),
    (
        "detected",
        r#"<path d="M17 2l4 4-4 4"/><path d="M3 11V9a3 3 0 0 1 3-3h15"/><path d="M7 22l-4-4 4-4"/><path d="M21 13v2a3 3 0 0 1-3 3H3"/>"#,
        1.8,
    ),
    ("planned", r#"<rect x="3" y="5" width="18" height="16" rx="3"/><path d="M3 10h18M8 3v4M16 3v4"/>"#, 1.8),
    (
        "transactions",
        r#"<path d="M9 6h12M9 12h12M9 18h12"/><circle cx="4" cy="6" r="1.2"/><circle cx="4" cy="12" r="1.2"/><circle cx="4" cy="18" r="1.2"/>"#,
        1.8,
    ),
    ("accounts", r#"<rect x="2" y="5" width="20" height="15" rx="3"/><path d="M2 10h20M6 15h4"/>"#, 1.8),
    (
        "settings",
        r#"<path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1"/><circle cx="15" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="17" cy="18" r="2"/>"#,
        1.8,
    ),
    ("x", r#"<path d="M6 6l12 12M18 6L6 18"/>"#, 2.4),
    ("check", r#"<path d="M4.5 12.5l5 5 10-11"/>"#, 2.4),
    ("dash", r#"<path d="M6 12h12"/>"#, 2.6),
    ("minimize", r#"<path d="M5 12h14"/>"#, 1.6),
    ("maximize", r#"<rect x="5" y="5" width="14" height="14" rx="2"/>"#, 1.6),
    ("close", r#"<path d="M6 6l12 12M18 6L6 18"/>"#, 1.6),
    ("lock", r#"<rect x="4" y="10" width="16" height="11" rx="3"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>"#, 1.8),
    ("upload", r#"<path d="M12 15V3M7 8l5-5 5 5"/><path d="M4 15v3a3 3 0 0 0 3 3h10a3 3 0 0 0 3-3v-3"/>"#, 1.7),
    ("bank", r#"<path d="M3 10l9-6 9 6M5 10v9M19 10v9M9 10v9M15 10v9M3 21h18"/>"#, 1.7),
    ("search", r#"<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>"#, 1.8),
    ("info", r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5M12 7.6v.1"/>"#, 2.0),
    ("phone", r#"<rect x="6" y="2.5" width="12" height="19" rx="2.5"/><path d="M10.5 18.5h3"/>"#, 1.8),
];

pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/InstrumentSans-Regular.ttf"),
    include_bytes!("../assets/fonts/InstrumentSans-Medium.ttf"),
    include_bytes!("../assets/fonts/InstrumentSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/InstrumentSans-Bold.ttf"),
];

pub const FONT_FAMILY: &str = "Instrument Sans";

/// Path of an icon for `gpui::svg().path(..)`.
pub fn icon(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}

#[derive(Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let Some(name) = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) else {
            return Ok(None);
        };
        Ok(ICONS.iter().find(|(n, _, _)| *n == name).map(|(_, body, width)| {
            Cow::Owned(
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
                )
                .into_bytes(),
            )
        }))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(if path.starts_with("icons") { ICONS.iter().map(|(n, _, _)| icon(n)).collect() } else { vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_loads_as_svg() {
        for (name, _, _) in ICONS {
            let bytes = Assets.load(&icon(name)).unwrap().expect(name);
            assert!(bytes.starts_with(b"<svg"));
        }
        assert!(Assets.load("icons/nope.svg").unwrap().is_none());
    }
}
