//! Design tokens and theme application.
//!
//! The palette follows a precise, low-chrome desktop language: a near-black
//! canvas with a four-step surface ladder, 1px hairline borders and one
//! lavender accent reserved for the primary action.

use gpui_kit::*;
use gpui_kit::component::theme::{Theme, ThemeMode};

use crate::config::ThemePreference;

/// Semantic colours for one appearance.
pub struct Palette {
    pub canvas: u32,
    pub surface: u32,
    pub surface_alt: u32,
    pub surface_lift: u32,
    pub hairline: u32,
    pub hairline_strong: u32,
    pub ink: u32,
    pub ink_subtle: u32,
    pub ink_tertiary: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub success: u32,
    pub warning: u32,
    pub danger: u32,
}

pub const DARK: Palette = Palette {
    canvas: 0x010102,
    surface: 0x0f1011,
    surface_alt: 0x141516,
    surface_lift: 0x18_191a,
    hairline: 0x23252a,
    hairline_strong: 0x34343a,
    ink: 0xf7f8f8,
    ink_subtle: 0x8a8f98,
    ink_tertiary: 0x62666d,
    accent: 0x5e6ad2,
    accent_hover: 0x828fff,
    success: 0x27a644,
    warning: 0xd9a53b,
    danger: 0xe5484d,
};

pub const LIGHT: Palette = Palette {
    canvas: 0xffffff,
    surface: 0xf5f6f6,
    surface_alt: 0xf6f7f7,
    surface_lift: 0xeeeeee,
    hairline: 0xe4e5e6,
    hairline_strong: 0xd0d1d3,
    ink: 0x08090a,
    ink_subtle: 0x5c6066,
    ink_tertiary: 0x8a8f98,
    accent: 0x5e6ad2,
    accent_hover: 0x4b57c4,
    success: 0x1f9c3c,
    warning: 0xb07b14,
    danger: 0xd33d43,
};

/// A palette hex as a paintable colour.
pub fn tint(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// The palette for the active appearance.
pub fn palette(cx: &App) -> &'static Palette {
    if Theme::global(cx).mode.is_dark() {
        &DARK
    } else {
        &LIGHT
    }
}

/// Resolve the preference against the OS appearance for `System`.
pub fn resolve_mode(preference: ThemePreference, window: &Window) -> ThemeMode {
    match preference {
        ThemePreference::System => ThemeMode::from(window.appearance()),
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    }
}

/// Switch appearance and re-tint every component token.
pub fn apply(mode: ThemeMode, window: &mut Window, cx: &mut App) {
    Theme::change(mode, Some(window), cx);
    let palette = if mode.is_dark() { &DARK } else { &LIGHT };

    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        colors.background = rgb(palette.canvas).into();
        colors.foreground = rgb(palette.ink).into();
        colors.border = rgb(palette.hairline).into();
        colors.input = rgb(palette.hairline_strong).into();
        colors.ring = rgb(palette.accent).into();
        colors.caret = rgb(palette.accent).into();
        colors.primary = rgb(palette.accent).into();
        colors.primary_hover = rgb(palette.accent_hover).into();
        colors.primary_active = rgb(palette.accent).into();
        colors.primary_foreground = rgb(0xffffff).into();
        colors.button_primary = rgb(palette.accent).into();
        colors.button_primary_hover = rgb(palette.accent_hover).into();
        colors.button_primary_active = rgb(palette.accent).into();
        colors.button_primary_foreground = rgb(0xffffff).into();
        colors.accent = rgb(palette.surface_alt).into();
        colors.accent_foreground = rgb(palette.ink).into();
        colors.secondary = rgb(palette.surface).into();
        colors.secondary_hover = rgb(palette.surface_alt).into();
        colors.secondary_active = rgb(palette.surface_lift).into();
        colors.secondary_foreground = rgb(palette.ink).into();
        colors.muted = rgb(palette.surface_alt).into();
        colors.muted_foreground = rgb(palette.ink_subtle).into();
        colors.button = rgb(palette.surface).into();
        colors.button_hover = rgb(palette.surface_alt).into();
        colors.button_active = rgb(palette.surface_lift).into();
        colors.button_foreground = rgb(palette.ink).into();
        colors.list = rgb(palette.canvas).into();
        colors.list_even = rgb(palette.surface).into();
        colors.list_hover = rgb(palette.surface_alt).into();
        colors.list_head = rgb(palette.surface).into();
        colors.list_active = rgb(palette.surface_alt).into();
        colors.list_active_border = rgb(palette.hairline_strong).into();
        colors.table = rgb(palette.canvas).into();
        colors.table_even = rgb(palette.surface).into();
        colors.table_hover = rgb(palette.surface_alt).into();
        colors.table_head = rgb(palette.surface).into();
        colors.table_row_border = rgb(palette.hairline).into();
        colors.status_bar = rgb(palette.surface).into();
        colors.status_bar_border = rgb(palette.hairline).into();
        colors.title_bar = rgb(palette.canvas).into();
        colors.title_bar_border = rgb(palette.hairline).into();
        colors.progress_bar = rgb(palette.accent).into();
        colors.selection = rgb(palette.surface_lift).into();
        colors.switch = rgb(palette.hairline_strong).into();
        colors.danger = rgb(palette.danger).into();
        colors.success = rgb(palette.success).into();
        colors.warning = rgb(palette.warning).into();
        colors.info = rgb(palette.accent).into();
        colors.popover = rgb(palette.surface_alt).into();
        colors.popover_foreground = rgb(palette.ink).into();
        colors.scrollbar = rgb(palette.surface_alt).into();
        colors.scrollbar_thumb = rgb(palette.hairline_strong).into();
        colors.tab = rgb(palette.canvas).into();
        colors.tab_active = rgb(palette.surface_alt).into();
        colors.tab_active_foreground = rgb(palette.ink).into();
        colors.tab_foreground = rgb(palette.ink_subtle).into();
        colors.tab_bar = rgb(palette.surface).into();
        colors.window_border = rgb(palette.hairline).into();
    });
}
