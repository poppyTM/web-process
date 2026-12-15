// unsafe_code waiver registered in .prumo/escape-hatches.json:
// libc kill/geteuid/localtime_r are used behind three small, SAFETY-commented calls.
mod core;
mod features;
mod infrastructure;

use gpui_kit::{
    px, size, AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions,
};

use crate::core::app_configuration::load_configuration;
use crate::core::interface_catalog::InterfaceCatalog;
use crate::features::process_manager::process_manager_view::ProcessManagerView;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx);
            gpui_kit::component::Theme::update(cx, |theme| {
                let accent = gpui_kit::hsla(221.0 / 360.0, 0.83, 0.53, 1.0);
                theme.colors.primary = accent;
                theme.colors.primary_hover = gpui_kit::hsla(221.0 / 360.0, 0.83, 0.46, 1.0);
                theme.colors.primary_active = gpui_kit::hsla(221.0 / 360.0, 0.80, 0.42, 1.0);
                theme.colors.primary_foreground = gpui_kit::white();
                theme.colors.ring = accent;
                theme.colors.background = gpui_kit::hsla(220.0 / 360.0, 0.33, 0.965, 1.0);
                theme.colors.foreground = gpui_kit::hsla(222.0 / 360.0, 0.32, 0.16, 1.0);
                theme.colors.muted_foreground = gpui_kit::hsla(215.0 / 360.0, 0.14, 0.46, 1.0);
                theme.colors.border = gpui_kit::hsla(220.0 / 360.0, 0.16, 0.90, 1.0);
                theme.colors.secondary = gpui_kit::hsla(220.0 / 360.0, 0.25, 0.97, 1.0);
                theme.colors.secondary_foreground = gpui_kit::hsla(222.0 / 360.0, 0.20, 0.28, 1.0);
            });

            let interface = InterfaceCatalog::for_language(load_configuration().language);
            let window_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1480.0), px(920.0)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some(interface.phrase("window_title").to_string().into()),
                    ..TitlebarOptions::default()
                }),
                ..WindowOptions::default()
            };

            gpui_kit::open_window(window_options, cx, |window, cx| {
                window.activate_window();
                cx.new(|cx| ProcessManagerView::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
