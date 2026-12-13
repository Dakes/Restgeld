//! Colour themes (app-shell: Themes, design D4). Views read only these tokens.
//! Catppuccin palettes: <https://github.com/catppuccin/palette>, MIT license.

use gpui::{Hsla, WindowAppearance, rgb};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeId {
    RgLight,
    RgDark,
    CtpLatte,
    CtpFrappe,
    CtpMacchiato,
    CtpMocha,
}

impl ThemeId {
    pub const ALL: [ThemeId; 6] =
        [Self::RgLight, Self::RgDark, Self::CtpLatte, Self::CtpFrappe, Self::CtpMacchiato, Self::CtpMocha];

    /// Display name in the current language ("restgeld Hell" (de) / "restgeld Light" (en)); the
    /// Catppuccin flavours are proper names and stay as they are.
    pub fn name(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::RgLight => rust_i18n::t!("theme.rg_light"),
            Self::RgDark => rust_i18n::t!("theme.rg_dark"),
            Self::CtpLatte => "Catppuccin Latte".into(),
            Self::CtpFrappe => "Catppuccin Frappé".into(),
            Self::CtpMacchiato => "Catppuccin Macchiato".into(),
            Self::CtpMocha => "Catppuccin Mocha".into(),
        }
    }

    /// restgeld Dark on a dark desktop, restgeld Light otherwise (app-shell: Default theme).
    pub fn default_for(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::RgDark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::RgLight,
        }
    }

    pub fn theme(self) -> Theme {
        let p = match self {
            Self::RgLight => [
                0xC9D0DA, 0xF4F5F8, 0xFFFFFF, 0xE1E5EC, 0x1B2232, 0x5A6375, 0x8A92A3, 0x1B2232, 0xAEB6C6, 0xFFFFFF,
                0x2D3445, 0x5E3A8C, 0x1F8A70, 0xC8423B, 0xB7791F,
            ],
            Self::RgDark => [
                0x0C1017, 0x161B26, 0x1F2533, 0x2C3343, 0xE6E9F0, 0xA3ABBC, 0x6F7889, 0x10141D, 0x7F889A, 0xFFFFFF,
                0x1E2431, 0xB396E0, 0x4FB89A, 0xE2675F, 0xD9A441,
            ],
            Self::CtpLatte => [
                0xDCE0E8, 0xEFF1F5, 0xFFFFFF, 0xCCD0DA, 0x4C4F69, 0x6C6F85, 0x9CA0B0, 0xE6E9EF, 0x7C7F93, 0x4C4F69,
                0xCCD0DA, 0x8839EF, 0x40A02B, 0xD20F39, 0xDF8E1D,
            ],
            Self::CtpFrappe => [
                0x232634, 0x303446, 0x414559, 0x51576D, 0xC6D0F5, 0xA5ADCE, 0x737994, 0x292C3C, 0x838BA7, 0xC6D0F5,
                0x414559, 0xCA9EE6, 0xA6D189, 0xE78284, 0xE5C890,
            ],
            Self::CtpMacchiato => [
                0x181926, 0x24273A, 0x363A4F, 0x494D64, 0xCAD3F5, 0xA5ADCB, 0x6E738D, 0x1E2030, 0x8087A2, 0xCAD3F5,
                0x363A4F, 0xC6A0F6, 0xA6DA95, 0xED8796, 0xEED49F,
            ],
            Self::CtpMocha => [
                0x11111B, 0x1E1E2E, 0x313244, 0x45475A, 0xCDD6F4, 0xA6ADC8, 0x6C7086, 0x181825, 0x7F849C, 0xCDD6F4,
                0x313244, 0xCBA6F7, 0xA6E3A1, 0xF38BA8, 0xF9E2AF,
            ],
        };
        let c = |i: usize| -> Hsla { rgb(p[i]).into() };
        Theme {
            id: self,
            backdrop: c(0),
            paper: c(1),
            card: c(2),
            line: c(3),
            ink: c(4),
            ink2: c(5),
            ink3: c(6),
            rail: c(7),
            rail_ink: c(8),
            rail_active: c(9),
            rail_pill: c(10),
            accent: c(11),
            pos: c(12),
            neg: c(13),
            warn: c(14),
            past: c(4),
            dark: !matches!(self, Self::RgLight | Self::CtpLatte),
        }
    }
}

/// Semantic colours, mirroring the CSS variables of `mockups/ui-v2.html`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub id: ThemeId,
    pub backdrop: Hsla,
    pub paper: Hsla,
    pub card: Hsla,
    pub line: Hsla,
    pub ink: Hsla,
    pub ink2: Hsla,
    pub ink3: Hsla,
    pub rail: Hsla,
    pub rail_ink: Hsla,
    pub rail_active: Hsla,
    pub rail_pill: Hsla,
    pub accent: Hsla,
    pub pos: Hsla,
    pub neg: Hsla,
    pub warn: Hsla,
    pub past: Hsla,
    pub dark: bool,
}

/// The active theme is a GPUI global so that widgets can read it while rendering.
impl gpui::Global for Theme {}

impl Theme {
    /// `color` mixed into the card colour, for tinted backgrounds (buttons, tags).
    pub fn soft(&self, color: Hsla) -> Hsla {
        self.card.blend(color.opacity(0.15))
    }

    /// A translucent version of `color` for bands and zones over the chart.
    pub fn wash(color: Hsla, alpha: f32) -> Hsla {
        color.opacity(alpha)
    }

    /// Background of segmented controls and ghost buttons.
    pub fn control_bg(&self) -> Hsla {
        self.ink.opacity(0.07)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(h: Hsla) -> u32 {
        let r = gpui::Rgba::from(h);
        let to = |v: f32| (v * 255.0).round() as u32;
        (to(r.r) << 16) | (to(r.g) << 8) | to(r.b)
    }

    #[test]
    fn catppuccin_values_match_the_official_palette() {
        let mocha = ThemeId::CtpMocha.theme();
        assert_eq!(hex(mocha.paper), 0x1E1E2E); // base
        assert_eq!(hex(mocha.accent), 0xCBA6F7); // mauve
        let latte = ThemeId::CtpLatte.theme();
        assert_eq!(hex(latte.ink), 0x4C4F69); // text
        assert_eq!(hex(latte.neg), 0xD20F39); // red
    }

    #[test]
    fn names_are_unique_and_all_themes_resolve() {
        let names: std::collections::BTreeSet<_> = ThemeId::ALL.iter().map(|t| t.name()).collect();
        assert_eq!(names.len(), ThemeId::ALL.len());
        for id in ThemeId::ALL {
            let t = id.theme();
            assert_eq!(t.id, id);
            assert_ne!(t.ink, t.paper, "{id:?} has no contrast");
        }
    }

    #[test]
    fn soft_colour_lies_between_card_and_colour() {
        let t = ThemeId::RgLight.theme();
        let s = gpui::Rgba::from(t.soft(t.pos));
        let card = gpui::Rgba::from(t.card);
        let pos = gpui::Rgba::from(t.pos);
        assert!(s.g <= card.g && s.g >= pos.g);
        assert!((s.a - 1.0).abs() < 1e-3);
    }

    #[test]
    fn default_follows_desktop() {
        assert_eq!(ThemeId::default_for(WindowAppearance::Dark), ThemeId::RgDark);
        assert_eq!(ThemeId::default_for(WindowAppearance::Light), ThemeId::RgLight);
    }
}
