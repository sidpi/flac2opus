//! The queue: filter pills, search field, a virtualized table and row actions.

use std::rc::Rc;

use gpui_kit::*;
use gpui_kit::base::{h_flex, v_flex, v_virtual_list};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::Disableable;

use crate::models::{format_bytes, TrackStatus};
use crate::state::{AppState, StatusFilter};
use crate::ui::design::{self, Palette};

const ROW_HEIGHT: f32 = 40.0;
const HEADER_HEIGHT: f32 = 26.0;
const STATUS_WIDTH: f32 = 92.0;
const FORMAT_WIDTH: f32 = 132.0;
const INPUT_WIDTH: f32 = 84.0;
const OUTPUT_WIDTH: f32 = 128.0;
const ACTION_WIDTH: f32 = 40.0;

pub fn render(
    state: &mut AppState,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let palette = design::palette(cx);

    v_flex()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .w_full()
        .overflow_hidden()
        .bg(rgb(palette.canvas))
        .child(filters(state, palette, cx))
        .child(
            h_flex()
                .h(px(HEADER_HEIGHT))
                .flex_shrink_0()
                .items_center()
                .px(px(10.0))
                .bg(rgb(palette.surface))
                .border_t(px(1.0))
                .border_b(px(1.0))
                .border_color(rgb(palette.hairline))
                .text_size(px(10.0))
                .text_color(rgb(palette.ink_tertiary))
                .child(header_cell("STATUS", STATUS_WIDTH))
                .child(div().flex_1().child("TRACK / ARTIST"))
                .child(header_cell("FORMAT", FORMAT_WIDTH))
                .child(header_cell("FLAC", INPUT_WIDTH))
                .child(header_cell("OPUS", OUTPUT_WIDTH))
                .child(div().w(px(ACTION_WIDTH))),
        )
        .child(queue_body(state, window, cx))
}

fn header_cell(label: &str, width: f32) -> impl IntoElement {
    div().w(px(width)).child(label.to_string())
}

fn filters(
    state: &mut AppState,
    palette: &'static Palette,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let active = state.filter;
    let search = state.search_input.clone();

    let mut pills = h_flex().gap(px(4.0));
    for filter in StatusFilter::ALL {
        let selected = filter == active;
        let count = state
            .tracks
            .iter()
            .filter(|track| filter.matches(track.status))
            .count();
        let listener = cx.listener(move |this, _, _, cx| this.set_filter(filter, cx));
        pills = pills.child(
            div()
                .id(ElementId::Name(
                    format!("filter-{}", filter.label()).into(),
                ))
                .flex()
                .items_center()
                .gap(px(5.0))
                .h(px(24.0))
                .px(px(9.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(if selected {
                    design::tint(palette.hairline_strong)
                } else {
                    design::tint(palette.hairline)
                })
                .bg(if selected {
                    design::tint(palette.surface_alt)
                } else {
                    design::tint(palette.canvas)
                })
                .text_size(px(11.0))
                .cursor_pointer()
                .text_color(rgb(if selected { palette.ink } else { palette.ink_subtle }))
                .hover(move |style| style.text_color(rgb(palette.ink)))
                .child(filter.label())
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(palette.ink_tertiary))
                        .child(count.to_string()),
                )
                .on_click(listener),
        );
    }

    h_flex()
        .w_full()
        .h(px(44.0))
        .flex_shrink_0()
        .items_center()
        .gap(px(10.0))
        .px(px(10.0))
        .child(pills)
        .child(div().flex_1())
        .child(
            div()
                .w(px(230.0))
                .child(Input::new(&search).cleanable(true).appearance(false)),
        )
}

fn queue_body(
    state: &mut AppState,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let palette = design::palette(cx);
    let rows = state.visible.len();

    if rows == 0 {
        let message = if state.tracks.is_empty() {
            "Drop FLAC files or folders here, or use Add Files."
        } else {
            "No tracks match this filter."
        };
        return v_flex()
            .flex_1()
            .h_full()
            .w_full()
            .min_h(px(0.0))
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(palette.ink_subtle))
                    .child(message),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.ink_tertiary))
                    .child("Nothing is encoded until you press Start."),
            )
            .into_any_element();
    }

    let entity = cx.entity();
    let sizes = Rc::new(vec![size(px(0.0), px(ROW_HEIGHT)); rows]);
    let list = v_virtual_list(
        entity,
        "queue-rows",
        sizes,
        |state: &mut AppState, range, window, cx| {
            range
                .map(|visible_index| {
                    // Always yield one element per visible slot: the virtual
                    // list relies on the row count it was built with.
                    match state.visible.get(visible_index).copied() {
                        Some(track_index) => state
                            .render_row(track_index, window, cx)
                            .unwrap_or_else(|| div().into_any_element()),
                        None => div().into_any_element(),
                    }
                })
                .collect::<Vec<AnyElement>>()
        },
    )
    // The virtual list paints nothing unless its own height is definite.
    .size_full();

    div()
        .flex_1()
        .h_full()
        .min_h(px(0.0))
        .w_full()
        .overflow_hidden()
        .child(list)
        .into_any_element()
}

impl AppState {
    fn render_row(
        &mut self,
        track_index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let track = self.tracks.get(track_index)?;
        let palette = design::palette(cx);
        let id = track.id;
        let status = track.status;
        let is_selected = self.pinned_error == Some(id);
        let is_hovered = self.hovered_error == Some(id);
        let failed = status == TrackStatus::Failed;
        let locked = self.running;

        let title = track.display_title();
        let artist = track.display_artist();
        let format = track.format_label();
        let input = format_bytes(track.input_bytes);
        let output = track.output_label();
        let source = track.source.to_string_lossy().into_owned();

        let mut row = h_flex()
            .id(ElementId::Name(format!("row-{id}").into()))
            .w_full()
            .h(px(ROW_HEIGHT))
            .items_center()
            .px(px(10.0))
            .gap(px(0.0))
            .bg(rgb(if is_selected || is_hovered {
                palette.surface_alt
            } else {
                palette.canvas
            }))
            .border_b(px(1.0))
            .border_color(rgb(palette.hairline))
            .hover(move |style| style.bg(rgb(palette.surface)))
            .child(
                div()
                    .w(px(STATUS_WIDTH))
                    .child(status_badge(status, palette)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(1.0))
                    .pr(px(12.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgb(if failed { palette.danger } else { palette.ink }))
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.0))
                            .text_color(rgb(palette.ink_tertiary))
                            .child(if failed {
                                source.clone()
                            } else {
                                artist.clone()
                            }),
                    ),
            )
            .child(
                div()
                    .w(px(FORMAT_WIDTH))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.ink_subtle))
                    .child(format),
            )
            .child(
                div()
                    .w(px(INPUT_WIDTH))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.ink_subtle))
                    .child(input),
            )
            .child(
                div()
                    .w(px(OUTPUT_WIDTH))
                    .text_size(px(11.0))
                    .text_color(rgb(match status {
                        TrackStatus::Done => palette.success,
                        _ => palette.ink_subtle,
                    }))
                    .child(output),
            )
            .child(
                div().w(px(ACTION_WIDTH)).child(
                    Button::new(("remove", id))
                        .label("×")
                        .ghost()
                        .compact()
                        .disabled(locked)
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_track(id, cx))),
                ),
            );

        if failed {
            row = row
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pinned_error = Some(id);
                    cx.notify();
                }))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.hovered_error = Some(id);
                        cx.notify();
                    } else if this.hovered_error == Some(id) {
                        this.hovered_error = None;
                        cx.notify();
                    }
                }));
        }

        Some(row.into_any_element())
    }
}

fn status_badge(status: TrackStatus, palette: &'static Palette) -> AnyElement {
    let color: Hsla = rgb(match status {
        TrackStatus::Queued => palette.ink_subtle,
        TrackStatus::Encoding => palette.accent,
        TrackStatus::Done => palette.success,
        TrackStatus::Skipped => palette.ink_tertiary,
        TrackStatus::Cancelled => palette.warning,
        TrackStatus::Failed => palette.danger,
    })
    .into();
    let suffix = if status == TrackStatus::Encoding {
        "…"
    } else {
        ""
    };

    h_flex()
        .gap(px(5.0))
        .items_center()
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(color),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(color)
                .child(format!("{}{suffix}", status.label())),
        )
        .into_any_element()
}

/// The failure details strip, shown while a failed row is hovered or pinned.
pub fn error_strip(
    state: &mut AppState,
    cx: &mut Context<AppState>,
) -> Option<AnyElement> {
    let track = state.error_track()?;
    let palette = design::palette(cx);
    let message = track
        .error
        .as_deref()
        .unwrap_or("opusenc failed without a message.");
    let source = track.source.to_string_lossy().into_owned();
    let can_retry = !state.running;

    Some(
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap(px(6.0))
            .p(px(12.0))
            .bg(rgb(palette.surface))
            .border_t(px(1.0))
            .border_color(rgb(palette.hairline))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.danger))
                            .child("opusenc stderr"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(10.0))
                            .text_color(rgb(palette.ink_tertiary))
                            .child(source),
                    )
                    .child(
                        Button::new("retry-failed")
                            .label("Retry Failed")
                            .compact()
                            .disabled(!can_retry)
                            .on_click(cx.listener(|this, _, _, cx| this.retry_failed(cx))),
                    )
                    .child(
                        Button::new("dismiss-error")
                            .label("Dismiss")
                            .ghost()
                            .compact()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pinned_error = None;
                                this.hovered_error = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .max_h(px(96.0))
                    .overflow_y_scrollbar()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(rgb(palette.canvas))
                    .border_1()
                    .border_color(rgb(palette.hairline))
                    .text_size(px(10.5))
                    .text_color(rgb(palette.ink_subtle))
                    .child(message.to_string()),
            )
            .into_any_element(),
    )
}
