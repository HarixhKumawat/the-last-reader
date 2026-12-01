//! App palette, type scale and reader themes.
//!
//! Paper first: warm cream, ink, one blue accent. The reader keeps Literata for prose.

use rune::tok::{Family, TextStyle};
use rune::{Color, oklch, oklcha};

use the_last_reader_core::model::{HighlightColor, ReaderTheme};

/// Shared spacing so screens breathe the same way.
pub mod space {
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 16.0;
}

pub mod radius {
    pub const SM: f32 = 6.0;
    pub const MD: f32 = 10.0;
    pub const LG: f32 = 16.0;
    pub const PILL: f32 = 999.0;
}

pub const SIDEBAR_WIDTH: f32 = 236.0;

/// macOS draws traffic lights over a full-size content view. Readers that start at x=0 must
/// leave this band clear.
pub const TITLEBAR_INSET: f32 = if cfg!(target_os = "macos") { 28.0 } else { 0.0 };
pub const COVER_W: f32 = 152.0;
pub const COVER_H: f32 = 228.0;

pub const READING_FAMILY: Family = Family::Named("Literata");

/// UI colours for one appearance.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub sidebar: Color,
    pub card: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub border: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub accent_soft: Color,
    pub gold: Color,
    pub hover: Color,
    pub scrim: Color,
    pub shadow: Color,
    pub danger: Color,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: oklch(0.185, 0.008, 70.0),
            sidebar: oklch(0.215, 0.01, 70.0),
            card: oklch(0.245, 0.012, 70.0),
            text: oklch(0.94, 0.008, 80.0),
            muted: oklch(0.71, 0.015, 75.0),
            faint: oklch(0.56, 0.015, 72.0),
            border: oklcha(1.0, 0.0, 0.0, 0.08),
            accent: oklch(0.78, 0.11, 250.0),
            on_accent: oklch(0.18, 0.02, 255.0),
            accent_soft: oklch(0.32, 0.045, 252.0),
            gold: oklch(0.79, 0.12, 82.0),
            hover: oklcha(1.0, 0.0, 0.0, 0.05),
            scrim: oklcha(0.0, 0.0, 0.0, 0.55),
            shadow: oklcha(0.0, 0.0, 0.0, 0.5),
            danger: oklch(0.7, 0.17, 25.0),
        }
    } else {
        Palette {
            bg: oklch(0.965, 0.013, 84.0),
            sidebar: oklch(0.938, 0.017, 82.0),
            card: oklch(0.995, 0.005, 90.0),
            text: oklch(0.24, 0.016, 65.0),
            muted: oklch(0.50, 0.022, 70.0),
            faint: oklch(0.66, 0.018, 75.0),
            border: oklcha(0.24, 0.016, 65.0, 0.12),
            accent: oklch(0.55, 0.19, 258.0),
            on_accent: oklch(0.99, 0.003, 90.0),
            accent_soft: oklch(0.92, 0.035, 255.0),
            gold: oklch(0.72, 0.12, 80.0),
            hover: oklcha(0.24, 0.016, 65.0, 0.055),
            scrim: oklcha(0.0, 0.0, 0.0, 0.38),
            shadow: oklcha(0.24, 0.03, 65.0, 0.18),
            danger: oklch(0.52, 0.17, 25.0),
        }
    }
}

/// The reader's paper, independent of UI chrome.
#[derive(Clone, Copy)]
pub struct Paper {
    pub bg: Color,
    pub chrome: Color,
    pub text: Color,
    pub muted: Color,
    pub rule: Color,
    pub accent: Color,
}

pub fn paper(theme: ReaderTheme) -> Paper {
    match theme {
        ReaderTheme::Sepia => Paper {
            bg: oklch(0.94, 0.035, 85.0),
            chrome: oklch(0.915, 0.04, 84.0),
            text: oklch(0.31, 0.03, 62.0),
            muted: oklch(0.55, 0.045, 68.0),
            rule: oklcha(0.31, 0.03, 62.0, 0.16),
            accent: oklch(0.52, 0.11, 55.0),
        },
        ReaderTheme::Light => Paper {
            bg: oklch(0.988, 0.006, 90.0),
            chrome: oklch(0.968, 0.008, 88.0),
            text: oklch(0.22, 0.012, 70.0),
            muted: oklch(0.51, 0.018, 75.0),
            rule: oklcha(0.22, 0.012, 70.0, 0.14),
            accent: oklch(0.52, 0.16, 255.0),
        },
        ReaderTheme::Dark => Paper {
            bg: oklch(0.18, 0.006, 70.0),
            chrome: oklch(0.215, 0.008, 70.0),
            text: oklch(0.88, 0.01, 80.0),
            muted: oklch(0.63, 0.012, 75.0),
            rule: oklcha(1.0, 0.0, 0.0, 0.12),
            accent: oklch(0.75, 0.09, 252.0),
        },
    }
}

/// Small caps overline used for section labels and metadata keys.
pub const OVERLINE: TextStyle = TextStyle::new(10.5, 600.0).tracking(0.9);
pub const UI: TextStyle = TextStyle::new(13.5, 400.0).lh(20.0);
pub const UI_MEDIUM: TextStyle = TextStyle::new(13.5, 500.0).lh(20.0);
pub const UI_SMALL: TextStyle = TextStyle::new(12.0, 400.0).lh(17.0);
pub const HERO: TextStyle = TextStyle::new(34.0, 500.0).family(READING_FAMILY).lh(40.0);
pub const DISPLAY: TextStyle = TextStyle::new(26.0, 500.0).family(READING_FAMILY).lh(32.0);
pub const CARD_TITLE: TextStyle = TextStyle::new(13.5, 500.0).lh(19.0);
pub const CARD_AUTHOR: TextStyle = TextStyle::new(12.0, 400.0).lh(17.0);

/// Display serif at an arbitrary size, for cover typography.
pub fn serif(size: f32) -> TextStyle {
    TextStyle::new(size, 500.0)
        .family(READING_FAMILY)
        .lh(size * 1.2)
}

/// Prose at the reader's chosen size and line height.
pub fn prose(size: f32, line_height: f32) -> TextStyle {
    TextStyle::new(size, 400.0)
        .family(READING_FAMILY)
        .lh(size * line_height)
}

/// Highlight tint for the current paper. Kept behind the ink, never on top of it.
pub fn highlight(color: HighlightColor, theme: ReaderTheme) -> Color {
    let (hue, chroma) = match color {
        HighlightColor::Gold => (85.0, 0.15),
        HighlightColor::Rose => (20.0, 0.13),
        HighlightColor::Sage => (150.0, 0.09),
        HighlightColor::Sky => (245.0, 0.10),
    };
    let lightness = match theme {
        ReaderTheme::Dark => 0.52,
        ReaderTheme::Sepia => 0.82,
        ReaderTheme::Light => 0.87,
    };
    oklch(lightness, chroma, hue).alpha(0.42)
}

/// Six muted cloth colours for generated covers, in the order a shelf cycles them.
type OklchTriple = (f32, f32, f32);
type ClothColours = (OklchTriple, OklchTriple);

pub fn cloth(index: usize) -> (Color, Color) {
    const COVERS: [ClothColours; 6] = [
        ((0.32, 0.06, 155.0), (0.93, 0.02, 90.0)),
        ((0.34, 0.09, 25.0), (0.94, 0.02, 85.0)),
        ((0.30, 0.07, 260.0), (0.93, 0.015, 85.0)),
        ((0.60, 0.10, 80.0), (0.23, 0.02, 70.0)),
        ((0.35, 0.07, 330.0), (0.94, 0.02, 85.0)),
        ((0.38, 0.06, 200.0), (0.93, 0.015, 85.0)),
    ];
    let (bg, ink) = COVERS[index % COVERS.len()];
    (oklch(bg.0, bg.1, bg.2), oklch(ink.0, ink.1, ink.2))
}
