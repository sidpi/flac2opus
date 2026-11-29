//! Root layout: toolbar, queue, settings panel, error strip, status bar.

use gpui_kit::*;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::Button;
use gpui_kit::component::ActiveTheme;

use crate::state::AppState;
use crate::ui::design::{self, Palette};
use crate::ui::{settings_panel, status_bar, toolbar, track_table};

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.recompute_visible();
        let palette = design::palette(cx);
        let banner = self
            .encoder_issue
            .clone()
            .map(|issue| encoder_banner(issue, palette, cx));
        let error_strip = track_table::error_strip(self, cx);

        v_flex()
            .size_full()
            .min_h(px(0.0))
            .overflow_hidden()
            .bg(rgb(palette.canvas))
            .text_color(rgb(palette.ink))
            .font_family(cx.theme().font_family.clone())
            .text_size(px(12.0))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().to_vec(), cx);
            }))
            .child(toolbar::render(self, window, cx))
            .children(banner)
            .child(
                // A plain row (not `h_flex`) so children stretch to the full
                // body height instead of being cross-axis centered: a centered
                // queue pane collapses to its header, and the virtual list then
                // gets zero height and paints no rows.
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_hidden()
                    .child(track_table::render(self, window, cx))
                    .child(settings_panel::render(self, window, cx)),
            )
            .children(error_strip)
            .child(status_bar::render(self, cx))
    }
}

/// Non-blocking banner shown when `opusenc` cannot be resolved.
fn encoder_banner(
    issue: String,
    palette: &'static Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let danger: Hsla = rgb(palette.danger).into();
    v_flex()
        .w_full()
        .flex_shrink_0()
        .gap(px(4.0))
        .px(px(14.0))
        .py(px(9.0))
        .bg(danger.alpha(0.10))
        .border_b(px(1.0))
        .border_color(danger.alpha(0.35))
        .child(
            h_flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.ink))
                        .child("opusenc not found — encoding is disabled"),
                )
                .child(div().flex_1())
                .child(
                    Button::new("recheck-banner")
                        .label("Check again")
                        .compact()
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_encoder(cx))),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(rgb(palette.ink_subtle))
                .child(issue),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(rgb(palette.ink_tertiary))
                .child(
                    "Windows: winget install Xiph.OpusTools  ·  macOS: brew install opus-tools  ·  \
                     Linux: apt install opus-tools. Then restart or press Check again.",
                ),
        )
        .into_any_element()
}
