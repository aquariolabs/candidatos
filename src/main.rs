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

    install_crash_log();
    log_line("iniciando");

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
            log_line("janela aberta");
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

fn log_path() -> std::path::PathBuf {
    db::data_dir().join("candidatos.log")
}

/// Registra uma linha no log em %APPDATA%\Candidatos\candidatos.log.
pub fn log_line(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{}] {msg}", db::now());
    }
}

/// Qualquer erro fatal vai para o log e aparece numa caixa de mensagem,
/// em vez de o app simplesmente sumir.
fn install_crash_log() {
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let msg = format!("ERRO: {info}\n{bt}");
        log_line(&msg);
        show_error(&format!(
            "O Candidatos encontrou um erro e precisa fechar.\n\n{info}\n\nDetalhes em:\n{}",
            log_path().display()
        ));
    }));
}

#[cfg(windows)]
fn show_error(text: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (t, c) = (wide(text), wide("Candidatos"));
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10);
    }
}

#[cfg(not(windows))]
fn show_error(text: &str) {
    eprintln!("{text}");
}
