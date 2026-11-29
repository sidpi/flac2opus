//! The top toolbar: queue actions, the primary Start/Cancel button, and the
//! appearance switch.

use gpui_kit::*;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Disableable;

use crate::config::ThemePreference;
use crate::state::AppState;
use crate::ui::design::{self, Palette};

pub fn render(state: &mut AppState, _window: &mut Window, cx: &mut Context<AppState>) -> impl IntoElement {
    let palette = design::palette(cx);
    let running = state.running;
    let can_start = state.can_start();
    let has_tracks = !state.tracks.is_empty();
    let can_clear_completed = state
        .tracks
        .iter()
        .any(|track| matches!(track.status, crate::models::TrackStatus::Done | crate::models::TrackStatus::Skipped));

    let primary = if running {
        Button::new("cancel-batch")
            .danger()
            .label("Cancel")
            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
    } else {
        Button::new("start-batch")
            .primary()
            .label("Start Encoding")
            .disabled(!can_start)
            .on_click(cx.listener(|this, _, _, cx| this.start(cx)))
    };

    h_flex()
        .w_full()
        .h(px(52.0))
        .flex_shrink_0()
        .items_center()
        .gap(px(8.0))
        .px(px(14.0))
        .bg(rgb(palette.canvas))
        .border_b(px(1.0))
        .border_color(rgb(palette.hairline))
        .child(
            v_flex()
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.ink))
                        .child("FLAC → Opus"),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(palette.ink_tertiary))
                        .child(state.settings.summary()),
                ),
        )
        .child(div().w(px(10.0)))
        .child(
            Button::new("add-files")
                .label("Add Files")
                .compact()
                .disabled(running || state.scanning)
                .on_click(cx.listener(|this, _, _window, cx| this.pick_files(cx))),
        )
        .child(
            Button::new("add-folder")
                .label("Add Folder")
                .compact()
                .disabled(running || state.scanning)
                .on_click(cx.listener(|this, _, _window, cx| this.pick_folder(cx))),
        )
        .child(
            Button::new("clear-completed")
                .label("Clear Completed")
                .compact()
                .disabled(running || !can_clear_completed)
                .on_click(cx.listener(|this, _, _, cx| this.clear_completed(cx))),
        )
        .child(
            Button::new("clear-all")
                .label("Clear All")
                .compact()
                .disabled(running || !has_tracks)
                .on_click(cx.listener(|this, _, _, cx| this.clear_all(cx))),
        )
        .child(div().flex_1())
        .child(theme_switch(state, palette, cx))
        .child(div().w(px(6.0)))
        .child(primary)
}

/// System / Light / Dark pill switch.
fn theme_switch(
    state: &mut AppState,
    palette: &'static Palette,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let active = state.theme;
    let mut group = h_flex()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(rgb(palette.surface))
        .border_1()
        .border_color(rgb(palette.hairline));

    for preference in ThemePreference::ALL {
        let selected = preference == active;
        let listener = cx.listener(move |this, _, window, cx| this.set_theme(preference, window, cx));
        group = group.child(
            div()
                .id(ElementId::Name(
                    format!("theme-{}", preference.label()).into(),
                ))
                .flex()
                .items_center()
                .justify_center()
                .h(px(22.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .text_size(px(11.0))
                .cursor_pointer()
                .bg(if selected {
                    design::tint(palette.surface_lift)
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                })
                .text_color(rgb(if selected { palette.ink } else { palette.ink_subtle }))
                .hover(move |style| style.text_color(rgb(palette.ink)))
                .child(preference.label())
                .on_click(listener),
        );
    }
    group
}
