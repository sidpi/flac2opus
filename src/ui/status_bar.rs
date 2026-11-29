//! Bottom status bar: overall progress, size comparison, workers, elapsed, ETA.

use gpui_kit::*;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::progress::Progress;

use crate::models::{format_bytes, format_duration};
use crate::state::AppState;
use crate::ui::design::{self, Palette};

pub fn render(state: &mut AppState, cx: &mut Context<AppState>) -> impl IntoElement {
    let palette = design::palette(cx);
    let stats = state.stats();
    let percent = stats.progress_fraction() * 100.0;
    let elapsed = state.elapsed();
    let eta = state.eta(&stats);
    let active = stats.encoding;

    // The saving is only meaningful once something has actually been converted.
    let size_line = if stats.done == 0 {
        format!(
            "Total FLAC: {} → Opus: 0 B",
            format_bytes(stats.input_bytes)
        )
    } else {
        format!(
            "Total FLAC: {} → Opus: {} ({:.1}% saved)",
            format_bytes(stats.input_bytes),
            format_bytes(stats.output_bytes),
            stats.saved_percent()
        )
    };

    h_flex()
        .w_full()
        .h(px(54.0))
        .flex_shrink_0()
        .items_center()
        .gap(px(16.0))
        .px(px(14.0))
        .bg(rgb(palette.surface))
        .border_t(px(1.0))
        .border_color(rgb(palette.hairline))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(5.0))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgb(palette.ink))
                                .child(if state.running {
                                    format!("Encoding {active} of {} remaining", stats.queued + stats.encoding)
                                } else if let Some(note) = state.status_note.as_deref() {
                                    note.to_string()
                                } else {
                                    "Idle".to_string()
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgb(palette.ink_tertiary))
                                .child(format!(
                                    "{}/{} · {:.0}%",
                                    stats.progressed(),
                                    stats.total,
                                    percent
                                )),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .child(
                            Progress::new("overall-progress")
                                .value(percent)
                                .color(rgb(palette.accent)),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap(px(2.0))
                .items_end()
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(palette.ink_subtle))
                        .child(size_line),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(palette.ink_tertiary))
                        .child(format!(
                            "{active} active worker(s) · elapsed {} · ETA {}",
                            format_duration(elapsed),
                            eta.map(format_duration).unwrap_or_else(|| "—".to_string())
                        )),
                ),
        )
        .child(worker_dots(active, stats.queued, palette))
}

/// A compact "how busy is the pool" indicator.
fn worker_dots(active: usize, queued: usize, palette: &'static Palette) -> impl IntoElement {
    let mut dots = h_flex().gap(px(3.0)).items_center();
    for index in 0..8 {
        let lit = index < active.min(8);
        dots = dots.child(
            div()
                .w(px(5.0))
                .h(px(5.0))
                .rounded(px(2.5))
                .bg(rgb(if lit { palette.accent } else { palette.hairline_strong })),
        );
    }
    dots.child(
        div()
            .ml(px(6.0))
            .text_size(px(10.0))
            .text_color(rgb(palette.ink_tertiary))
            .child(format!("{queued} waiting")),
    )
}
