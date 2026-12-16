mod s0b;
mod views;

use gpui_kit::assets::AllAssets;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::*;

use views::{Opts, Spike};

fn main() {
    let opts = Opts::parse();
    println!("[s0] start pid={} bench={} bg={:?} native_titlebar={}", std::process::id(), opts.bench, opts.bg, opts.native_titlebar);
    let app = gpui_kit::application().with_assets(AllAssets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(if opts.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);

        let mut options = if opts.native_titlebar {
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Zapive GPUI S0".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }
        } else {
            TitleBar::window_options()
        };
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1100.), px(720.)),
            cx,
        )));
        options.window_min_size = Some(size(px(640.), px(420.)));
        options.window_background = opts.bg;
        #[cfg(target_os = "macos")]
        if opts.bg != WindowBackgroundAppearance::Opaque {
            options.window_background = WindowBackgroundAppearance::Transparent;
        }

        let o = opts.clone();
        #[cfg(target_os = "macos")]
        let want_glass = opts.bg != WindowBackgroundAppearance::Opaque;
        if opts.s0b {
            gpui_kit::open_window(options, cx, move |window, cx| {
                let o = o.clone();
                cx.new(|cx| s0b::S0b::new(o, window, cx))
            })
            .expect("open_window failed");
        } else {
            let (_handle, _view) = gpui_kit::open_window(options, cx, move |window, cx| {
                let o = o.clone();
                cx.new(|cx| {
                    #[allow(unused_mut)]
                    let mut spike = Spike::new(o, window, cx);
                    #[cfg(target_os = "macos")]
                    if want_glass {
                        match gpui_s0::glass::attach_below(&*window) {
                            Some(pane) => spike.retain_native_pane(pane),
                            None => println!("[s0] glass: attach_below returned None (not main thread or no NSView)"),
                        }
                    }
                    spike
                })
            })
            .expect("open_window failed");
        }


        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                println!("[s0] last window closed -> quit");
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
    println!("[s0] run() returned: clean exit");
}
