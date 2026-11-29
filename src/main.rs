#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! FLAC → Opus: batch converts FLAC libraries with `opusenc`.

mod config;
mod encoder;
mod models;
mod scanner;
mod state;
mod ui;

use gpui_kit::*;

use state::AppState;

fn main() {
    let application = gpui_kit::application().with_assets(gpui_kit::assets::Assets);

    application.run(|cx| {
        gpui_kit::init(cx);

        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("FLAC → Opus".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            is_resizable: true,
            ..Default::default()
        };

        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| AppState::new(window, cx))
        });

        if let Err(error) = opened {
            eprintln!("could not open the main window: {error:#}");
        }
    });
}
