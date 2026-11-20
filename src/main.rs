// Sem janela de console no Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod api;
mod app;
mod claude;
mod db;
mod seed;

use gpui_kit::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|a| a == "api").unwrap_or(false) {
        // Modo linha de comando usado pelo Claude Code para gravar no app.
        #[cfg(windows)]
        attach_console();
        if let Err(e) = api::run(&args[1..]) {
            eprintln!("erro: {e:#}");
            println!("{}", serde_json::json!({"ok": false, "error": format!("{e:#}")}));
            std::process::exit(1);
        }
        return;
    }

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx);
            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Candidatos".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(960.), px(600.))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| app::CandidatosApp::new(window, cx)))
                .expect("não consegui abrir a janela");
            cx.activate(true);
        });
}

/// Um executável com `windows_subsystem = "windows"` não tem console; quando o
/// Claude Code chama `candidatos api`, a saída vai por pipe e funciona mesmo
/// assim. Se rodar de um terminal, conecta ao console do pai para mostrar texto.
#[cfg(windows)]
fn attach_console() {
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    unsafe {
        AttachConsole(u32::MAX);
    }
}
