//! Collapsible right-hand settings: bitrate, mode, complexity, workers, output.

use gpui_kit::*;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable;

use crate::models::{
    BITRATE_PRESETS, BitrateMode, ConflictPolicy, OutputMode, logical_cpu_count,
};
use crate::state::AppState;
use crate::ui::design::{self, Palette};

pub fn render(
    state: &mut AppState,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let palette = design::palette(cx);

    if !state.settings_open {
        return v_flex()
            .w(px(36.0))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .pt(px(10.0))
            .bg(rgb(palette.canvas))
            .border_l(px(1.0))
            .border_color(rgb(palette.hairline))
            .child(
                Button::new("open-settings")
                    .label("‹")
                    .ghost()
                    .compact()
                    .tooltip("Show settings")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_settings(cx))),
            )
            .into_any_element();
    }

    let locked = state.running;

    v_flex()
        .w(px(320.0))
        .h_full()
        .min_h(px(0.0))
        .flex_shrink_0()
        .bg(rgb(palette.canvas))
        .border_l(px(1.0))
        .border_color(rgb(palette.hairline))
        .child(
            h_flex()
                .w_full()
                .h(px(40.0))
                .flex_shrink_0()
                .items_center()
                .px(px(12.0))
                .border_b(px(1.0))
                .border_color(rgb(palette.hairline))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.ink))
                        .child("Encode settings"),
                )
                .child(
                    Button::new("close-settings")
                        .label("›")
                        .ghost()
                        .compact()
                        .tooltip("Hide settings")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_settings(cx))),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .gap(px(16.0))
                .px(px(12.0))
                .pt(px(14.0))
                .pb(px(16.0))
                .overflow_y_scrollbar()
                .child(bitrate_section(state, palette, cx))
                .child(quality_section(state, palette, locked, cx))
                .child(workers_section(state, palette, locked, cx))
                .child(output_section(state, palette, locked, cx))
                .child(encoder_section(state, palette, cx)),
        )
        .into_any_element()
}

fn section_label(label: &str, palette: &'static Palette) -> impl IntoElement {
    div()
        .text_size(px(10.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(palette.ink_tertiary))
        .child(label.to_string())
}

fn pill(
    id: String,
    label: String,
    selected: bool,
    enabled: bool,
    palette: &'static Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .items_center()
        .justify_center()
        .h(px(24.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(if selected {
            design::tint(palette.accent)
        } else {
            design::tint(palette.hairline)
        })
        .bg(if selected {
            design::tint(palette.accent).alpha(0.16)
        } else {
            design::tint(palette.surface)
        })
        .text_size(px(11.0))
        .cursor_pointer()
        .text_color(rgb(if !enabled {
            palette.ink_tertiary
        } else if selected {
            palette.ink
        } else {
            palette.ink_subtle
        }))
        .hover(move |style| style.text_color(rgb(palette.ink)))
        .child(label)
        .on_click(move |event, window, cx| {
            if enabled {
                on_click(event, window, cx);
            }
        })
        .into_any_element()
}

fn bitrate_section(
    state: &mut AppState,
    palette: &'static Palette,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let locked = state.running;
    let current = state.settings.bitrate_kbps;
    let bitrate_input = state.bitrate_input.clone();

    let mut presets = h_flex().gap(px(4.0));
    for preset in BITRATE_PRESETS {
        presets = presets.child(pill(
            format!("bitrate-{preset}"),
            preset.to_string(),
            current == preset,
            !locked,
            palette,
            cx.listener(move |this, _, window, cx| this.set_bitrate(preset, window, cx)),
        ));
    }

    v_flex()
        .gap(px(8.0))
        .child(section_label("BITRATE (kbps)", palette))
        .child(presets)
        .child(
            h_flex()
                .gap(px(8.0))
                .items_center()
                .child(div().w(px(88.0)).child(Input::new(&bitrate_input).disabled(locked)))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(palette.ink_tertiary))
                        .child("custom · 6–510"),
                ),
        )
}

fn quality_section(
    state: &mut AppState,
    palette: &'static Palette,
    locked: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let mode = state.settings.bitrate_mode;
    let complexity = state.settings.complexity;
    let slider = state.complexity_slider.clone();

    let mut modes = h_flex().gap(px(4.0));
    for option in BitrateMode::ALL {
        modes = modes.child(pill(
            format!("mode-{}", option.label()),
            option.label().to_string(),
            mode == option,
            !locked,
            palette,
            cx.listener(move |this, _, _, cx| this.set_bitrate_mode(option, cx)),
        ));
    }

    v_flex()
        .gap(px(8.0))
        .child(section_label("BITRATE MODE", palette))
        .child(modes)
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(section_label("COMPLEXITY", palette))
                .child(div().flex_1())
                .child(
                    Button::new("complexity-minus")
                        .label("−")
                        .ghost()
                        .compact()
                        .disabled(locked || complexity == 0)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let next = this.settings.complexity.saturating_sub(1);
                            this.set_complexity(next, window, cx);
                        })),
                )
                .child(
                    div()
                        .w(px(18.0))
                        .text_size(px(11.0))
                        .text_color(rgb(palette.ink))
                        .child(complexity.to_string()),
                )
                .child(
                    Button::new("complexity-plus")
                        .label("+")
                        .ghost()
                        .compact()
                        .disabled(locked || complexity >= 10)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let next = (this.settings.complexity + 1).min(10);
                            this.set_complexity(next, window, cx);
                        })),
                ),
        )
        .child(div().w_full().child(Slider::new(&slider).horizontal().disabled(locked)))
        .child(
            div()
                .text_size(px(10.0))
                .text_color(rgb(palette.ink_tertiary))
                .child("10 spends the most CPU for the last few kbps."),
        )
}

fn workers_section(
    state: &mut AppState,
    palette: &'static Palette,
    locked: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let workers = state.settings.workers;
    let max = logical_cpu_count().max(1);

    h_flex()
        .items_center()
        .gap(px(8.0))
        .child(section_label("WORKERS", palette))
        .child(div().flex_1())
        .child(
            Button::new("workers-minus")
                .label("−")
                .ghost()
                .compact()
                .disabled(locked || workers <= 1)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = this.settings.workers.saturating_sub(1).max(1);
                    this.set_workers(next, cx);
                })),
        )
        .child(
            div()
                .w(px(52.0))
                .text_size(px(11.0))
                .text_color(rgb(palette.ink))
                .child(format!("{workers} / {max}")),
        )
        .child(
            Button::new("workers-plus")
                .label("+")
                .ghost()
                .compact()
                .disabled(locked || workers >= max)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = (this.settings.workers + 1).min(max);
                    this.set_workers(next, cx);
                })),
        )
}

fn output_section(
    state: &mut AppState,
    palette: &'static Palette,
    locked: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let mode = state.settings.output_mode;
    let conflict = state.settings.conflict_policy;
    let directory = state
        .settings
        .output_dir
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "No folder selected".to_string());
    let has_directory = state.settings.output_dir.is_some();
    let preserve = state.settings.preserve_structure;
    let keep_art = state.settings.keep_album_art;
    let skip_existing = conflict == ConflictPolicy::SkipExisting;

    let mut modes = h_flex().gap(px(4.0));
    for option in OutputMode::ALL {
        modes = modes.child(pill(
            format!("output-{}", option.label()),
            option.label().to_string(),
            mode == option,
            !locked,
            palette,
            cx.listener(move |this, _, _, cx| this.toggle_output_mode(option, cx)),
        ));
    }

    let mut conflicts = h_flex().gap(px(4.0));
    for option in ConflictPolicy::ALL {
        conflicts = conflicts.child(pill(
            format!("conflict-{}", option.label()),
            option.label().to_string(),
            conflict == option,
            !locked,
            palette,
            cx.listener(move |this, _, _, cx| this.set_conflict_policy(option, cx)),
        ));
    }

    v_flex()
        .gap(px(8.0))
        .child(section_label("OUTPUT", palette))
        .child(modes)
        .child(
            h_flex()
                .gap(px(8.0))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(rgb(if has_directory {
                            palette.ink_subtle
                        } else {
                            palette.ink_tertiary
                        }))
                        .child(directory),
                )
                .child(
                    Button::new("pick-output")
                        .label("Choose…")
                        .compact()
                        .disabled(locked)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_output_dir(cx))),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Switch::new("preserve-structure")
                        .checked(preserve)
                        .disabled(locked)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_preserve_structure(*checked, cx);
                        })),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.ink_subtle))
                        .child("Preserve folder structure"),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Switch::new("skip-existing")
                        .checked(skip_existing)
                        .disabled(locked)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            let policy = if *checked {
                                ConflictPolicy::SkipExisting
                            } else {
                                ConflictPolicy::Overwrite
                            };
                            this.set_conflict_policy(policy, cx);
                        })),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.ink_subtle))
                        .child("Skip existing files"),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Switch::new("keep-album-art")
                        .checked(keep_art)
                        .disabled(locked)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_keep_album_art(*checked, cx);
                        })),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.ink_subtle))
                        .child("Keep album art"),
                ),
        )
        .child(section_label("ON CONFLICT", palette).into_any_element())
        .child(conflicts)
}

fn encoder_section(
    state: &mut AppState,
    palette: &'static Palette,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let version = state
        .encoder
        .as_ref()
        .map(|encoder| {
            format!(
                "{} · {} · {}",
                encoder.name(),
                encoder.version(),
                encoder.program().display()
            )
        })
        .unwrap_or_else(|| "Not found".to_string());

    v_flex()
        .gap(px(8.0))
        .child(section_label("ENCODER", palette))
        .child(
            div()
                .text_size(px(10.0))
                .text_color(rgb(if state.encoder.is_some() {
                    palette.ink_subtle
                } else {
                    palette.danger
                }))
                .child(version),
        )
        .child(
            h_flex()
                .gap(px(8.0))
                .child(
                    Button::new("recheck-encoder")
                        .label("Re-check")
                        .compact()
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_encoder(cx))),
                )
                .child(
                    Button::new("install-hint")
                        .label("Install guide")
                        .ghost()
                        .compact()
                        .on_click(|_, _, cx| {
                            cx.open_url("https://opus-codec.org/downloads/");
                        }),
                ),
        )
}
