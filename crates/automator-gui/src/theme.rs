use rune::{Color, Icon, TextStyle};

fn srgb_to_linear(u: u8) -> f32 {
    let c = u as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts 8-bit sRGB + alpha to Rune's linear sRGB `Color`.
pub fn srgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        r: srgb_to_linear(r),
        g: srgb_to_linear(g),
        b: srgb_to_linear(b),
        a: a as f32 / 255.0,
    }
}

// ---------- Color Palette (Minimal Dark + #FF4D63 Coral-Rose Brand) ----------

pub fn bg() -> Color { srgba(0x0D, 0x0E, 0x12, 255) }
pub fn card() -> Color { srgba(0x13, 0x15, 0x1B, 255) }
pub fn surface_1() -> Color { srgba(0x17, 0x19, 0x20, 255) }
pub fn surface_2() -> Color { srgba(0x20, 0x23, 0x2D, 255) }
pub fn surface_hover() -> Color { srgba(0x27, 0x2B, 0x37, 255) }
pub fn hairline() -> Color { srgba(0xFF, 0xFF, 0xFF, 18) }
pub fn column_divider() -> Color { srgba(0xFF, 0xFF, 0xFF, 13) }
pub fn backdrop() -> Color { srgba(0x00, 0x00, 0x00, 185) }

pub fn text_primary() -> Color { srgba(0xEC, 0xEE, 0xF4, 255) }
pub fn text_muted() -> Color { srgba(0x8E, 0x95, 0xA6, 255) }
pub fn text_subtle() -> Color { srgba(0x63, 0x6A, 0x7A, 255) }

// Primary Brand Color: #febc58
pub fn brand() -> Color { srgba(0xFE, 0xBC, 0x58, 255) }
pub fn brand_hover() -> Color { srgba(0xFF, 0xCB, 0x78, 255) }
pub fn brand_soft() -> Color { srgba(0xFE, 0xBC, 0x58, 30) }
pub fn brand_soft_hover() -> Color { srgba(0xFE, 0xBC, 0x58, 56) }
pub fn brand_fg() -> Color { srgba(0x14, 0x12, 0x0E, 255) }

pub fn success() -> Color { srgba(0x34, 0xD3, 0x99, 255) }
pub fn success_soft() -> Color { srgba(0x34, 0xD3, 0x99, 32) }
pub fn warning() -> Color { srgba(0xF5, 0xA6, 0x23, 255) }
pub fn warning_soft() -> Color { srgba(0xF5, 0xA6, 0x23, 32) }
pub fn danger() -> Color { srgba(0xFF, 0x5C, 0x6C, 255) }
pub fn danger_soft() -> Color { srgba(0xFF, 0x5C, 0x6C, 32) }

// ---------- Tight Geometric Radii ----------

pub const RADIUS_SM: f32 = 4.0;
pub const RADIUS_MD: f32 = 6.0;
pub const RADIUS_LG: f32 = 8.0;

// ---------- Typography (ITF Qomra Arabic + Monospace for slugs/logs) ----------

pub const FONT_SANS: &str = "\"itf Qomra Arabic\", \"Noto Sans Arabic\", sans-serif";
pub const FONT_MONO: &str = "ui-monospace, \"JetBrains Mono\", monospace";

pub fn t_title() -> TextStyle {
    TextStyle::new(16.0, 700.0).lh(24.0)
}

pub fn t_heading() -> TextStyle {
    TextStyle::new(14.0, 700.0).lh(22.0)
}

pub fn t_section() -> TextStyle {
    TextStyle::new(12.5, 700.0).lh(20.0)
}

pub fn t_body() -> TextStyle {
    TextStyle::new(13.5, 400.0).lh(21.0)
}

pub fn t_label() -> TextStyle {
    TextStyle::new(12.0, 500.0).lh(18.0)
}

pub fn t_caption() -> TextStyle {
    TextStyle::new(11.0, 400.0).lh(16.0)
}

pub fn t_mono() -> TextStyle {
    TextStyle::new(11.5, 400.0).mono().lh(18.0)
}

// ---------- Solid SVG Icons ----------

pub static ICON_PLAY: Icon = Icon::svg(
    "play",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" d="M6.3 2.84A1.5 1.5 0 0 0 4 4.11v11.78a1.5 1.5 0 0 0 2.3 1.27l9.344-5.891a1.5 1.5 0 0 0 0-2.538L6.3 2.841Z"/></svg>"#,
);

pub static ICON_QUEUE_UP: Icon = Icon::svg(
    "queue-up",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" fill-rule="evenodd" d="M10 17a.75.75 0 0 1-.75-.75V5.612L5.29 9.77a.75.75 0 0 1-1.08-1.04l5.25-5.5a.75.75 0 0 1 1.08 0l5.25 5.5a.75.75 0 1 1-1.08 1.04l-3.96-4.158V16.25A.75.75 0 0 1 10 17Z" clip-rule="evenodd"/></svg>"#,
);

pub static ICON_PAUSE: Icon = Icon::svg(
    "pause",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" d="M5.75 3a.75.75 0 0 0-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 0 0 .75-.75V3.75A.75.75 0 0 0 7.25 3h-1.5ZM12.75 3a.75.75 0 0 0-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 0 0 .75-.75V3.75a.75.75 0 0 0-.75-.75h-1.5Z"/></svg>"#,
);

pub static ICON_CLOSE: Icon = Icon::svg(
    "close",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" d="M6.28 5.22a.75.75 0 0 0-1.06 1.06L8.94 10l-3.72 3.72a.75.75 0 1 0 1.06 1.06L10 11.06l3.72 3.72a.75.75 0 1 0 1.06-1.06L11.06 10l3.72-3.72a.75.75 0 0 0-1.06-1.06L10 8.94 6.28 5.22Z"/></svg>"#,
);

pub static ICON_PLUS: Icon = Icon::svg(
    "plus",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" d="M10.75 4.75a.75.75 0 0 0-1.5 0v4.5h-4.5a.75.75 0 0 0 0 1.5h4.5v4.5a.75.75 0 0 0 1.5 0v-4.5h4.5a.75.75 0 0 0 0-1.5h-4.5v-4.5Z"/></svg>"#,
);

pub static ICON_KITTY: Icon = Icon::svg(
    "open-kitty",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" fill-rule="evenodd" d="M4.25 5.5a.75.75 0 0 0-.75.75v8.5c0 .414.336.75.75.75h8.5a.75.75 0 0 0 .75-.75v-4a.75.75 0 0 1 1.5 0v4A2.25 2.25 0 0 1 12.75 17h-8.5A2.25 2.25 0 0 1 2 14.75v-8.5A2.25 2.25 0 0 1 4.25 4h5a.75.75 0 0 1 0 1.5h-5Z" clip-rule="evenodd"/><path fill="currentColor" fill-rule="evenodd" d="M6.194 12.753a.75.75 0 0 0 1.06.053L16.5 4.44v2.81a.75.75 0 0 0 1.5 0v-4.5a.75.75 0 0 0-.75-.75h-4.5a.75.75 0 0 0 0 1.5h2.553l-9.056 8.194a.75.75 0 0 0-.053 1.06Z" clip-rule="evenodd"/></svg>"#,
);

pub static ICON_SETTINGS: Icon = Icon::svg(
    "settings",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" fill-rule="evenodd" d="M7.84 1.804A1 1 0 0 1 8.82 1h2.36a1 1 0 0 1 .98.804l.331 1.652a6.993 6.993 0 0 1 1.929 1.115l1.598-.54a1 1 0 0 1 1.186.447l1.18 2.044a1 1 0 0 1-.205 1.251l-1.267 1.113a7.047 7.047 0 0 1 0 2.228l1.267 1.113a1 1 0 0 1 .206 1.25l-1.18 2.045a1 1 0 0 1-1.187.447l-1.598-.54a6.993 6.993 0 0 1-1.929 1.115l-.33 1.652a1 1 0 0 1-.98.804H8.82a1 1 0 0 1-.98-.804l-.331-1.652a6.993 6.993 0 0 1-1.929-1.115l-1.598.54a1 1 0 0 1-1.186-.447l-1.18-2.044a1 1 0 0 1 .205-1.251l1.267-1.114a7.05 7.05 0 0 1 0-2.227L1.821 7.773a1 1 0 0 1-.206-1.25l1.18-2.045a1 1 0 0 1 1.187-.447l1.598.54A6.992 6.992 0 0 1 7.51 3.456l.33-1.652ZM10 13a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z" clip-rule="evenodd"/></svg>"#,
);

pub static ICON_CHECK: Icon = Icon::svg(
    "check",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" fill-rule="evenodd" d="M16.704 4.153a.75.75 0 0 1 .143 1.052l-8 10.5a.75.75 0 0 1-1.127.075l-4.5-4.5a.75.75 0 0 1 1.06-1.06l3.894 3.893 7.48-9.817a.75.75 0 0 1 1.05-.143Z" clip-rule="evenodd"/></svg>"#,
);

pub static ICON_REFRESH: Icon = Icon::svg(
    "refresh",
    r#"<svg viewBox="0 0 20 20"><path fill="currentColor" fill-rule="evenodd" d="M15.312 11.424a5.5 5.5 0 0 1-9.201 2.466l-.312-.311h2.433a.75.75 0 0 0 0-1.5H3.989a.75.75 0 0 0-.75.75v4.242a.75.75 0 0 0 1.5 0v-2.43l.31.31a7 7 0 0 0 11.712-3.138.75.75 0 0 0-1.449-.39Zm1.23-3.723a.75.75 0 0 0 .219-.53V2.929a.75.75 0 0 0-1.5 0V5.36l-.31-.31A7 7 0 0 0 3.239 8.188a.75.75 0 1 0 1.448.389A5.5 5.5 0 0 1 13.89 6.11l.311.31h-2.432a.75.75 0 0 0 0 1.5h4.243a.75.75 0 0 0 .53-.219Z" clip-rule="evenodd"/></svg>"#,
);
