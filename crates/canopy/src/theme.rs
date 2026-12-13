//! Colours and type, following the system's light or dark appearance.
//!
//! Ice blue is for selection (and focus, once there are fields). Amber is only for warnings. The state colours (`ok`,
//! `warn`, `fail`, `idle`) mean a repository's state and nothing else.

use gpui::{App, Global, Hsla, Rgba, WindowAppearance, rgb, rgba};

/// IBM Plex Sans, for text.
pub const SANS: &str = "IBM Plex Sans";
/// IBM Plex Mono, for branch names, commit IDs, counts and times.
pub const MONO: &str = "IBM Plex Mono";

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface_alt: Hsla,
    pub hover: Hsla,
    /// Ice blue: what's selected or active.
    pub selected: Hsla,
    /// Ice blue, solid: the active tab's underline, a chosen tile's edge.
    pub accent: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    /// Nothing needs attention.
    pub ok: Hsla,
    pub ok_soft: Hsla,
    /// Amber: work that exists only here.
    pub warn: Hsla,
    pub warn_soft: Hsla,
    /// Something half-done that blocks other work.
    pub fail: Hsla,
    pub fail_soft: Hsla,
    /// Worth knowing, nothing to do.
    pub idle: Hsla,
    pub idle_soft: Hsla,
}

fn c(color: Rgba) -> Hsla {
    color.into()
}

impl Theme {
    pub fn light() -> Self {
        Self {
            bg: c(rgb(0xf4f6f8)),
            surface: c(rgb(0xffffff)),
            surface_alt: c(rgb(0xf8fafb)),
            hover: c(rgba(0x1b27330a)),
            selected: c(rgba(0x5aa9e61f)),
            accent: c(rgb(0x3f8fd2)),
            border: c(rgb(0xdde3e9)),
            text: c(rgb(0x1b2733)),
            text_muted: c(rgb(0x4d5b69)),
            text_faint: c(rgb(0x8796a5)),
            ok: c(rgb(0x2e8a57)),
            ok_soft: c(rgba(0x2e8a571a)),
            warn: c(rgb(0xb7791f)),
            warn_soft: c(rgba(0xe0a32e24)),
            fail: c(rgb(0xc94040)),
            fail_soft: c(rgba(0xc940401a)),
            idle: c(rgb(0x6b7c8d)),
            idle_soft: c(rgba(0x6b7c8d1a)),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg: c(rgb(0x161b21)),
            surface: c(rgb(0x1d232a)),
            surface_alt: c(rgb(0x222932)),
            hover: c(rgba(0xffffff0b)),
            selected: c(rgba(0x7cc0f229)),
            accent: c(rgb(0x7cc0f2)),
            border: c(rgb(0x2e3742)),
            text: c(rgb(0xe6ebf0)),
            text_muted: c(rgb(0xa9b5c1)),
            text_faint: c(rgb(0x6e7c8a)),
            ok: c(rgb(0x5cc28a)),
            ok_soft: c(rgba(0x5cc28a1f)),
            warn: c(rgb(0xf0b44a)),
            warn_soft: c(rgba(0xf0b44a24)),
            fail: c(rgb(0xef6b6b)),
            fail_soft: c(rgba(0xef6b6b24)),
            idle: c(rgb(0x8d9cab)),
            idle_soft: c(rgba(0x8d9cab1f)),
        }
    }

    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            _ => Self::light(),
        }
    }
}

impl Global for Theme {}

/// The current theme.
pub fn theme(cx: &App) -> Theme {
    *cx.global::<Theme>()
}

/// The fonts, compiled into the app so it looks the same everywhere (SIL Open Font License:
/// `assets/fonts/LICENSE.txt`).
pub fn load_fonts(cx: &App) {
    let fonts = [
        include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf").as_slice(),
        include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf").as_slice(),
        include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf").as_slice(),
        include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf").as_slice(),
        include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf").as_slice(),
    ];
    if let Err(e) = cx
        .text_system()
        .add_fonts(fonts.into_iter().map(std::borrow::Cow::Borrowed).collect())
    {
        eprintln!("couldn't load the bundled fonts: {e:#}");
    }
}
