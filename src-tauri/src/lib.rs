//! Traductor al árabe egipcio en la bandeja del sistema.
//!
//! Seleccionas texto en cualquier programa, pulsas el atajo (Ctrl+Alt+E por
//! defecto) y aparece una ventanita junto al cursor con la frase en egipcio,
//! su transliteración y el audio. La traducción la hace el servidor de
//! arabe_cuadernillos (`POST /translate`); esta app solo captura el texto,
//! llama al servidor y enseña el resultado.

mod capture;
mod credentials;
mod settings;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as AutostartExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use settings::Settings;

/// Texto más largo que acepta el servidor (scripts/translator.py, MAX_CHARS).
const MAX_CHARS: usize = 400;
const POPUP: &str = "popup";
const SETTINGS: &str = "settings";

struct AppState {
    settings: Mutex<Settings>,
    http: reqwest::Client,
    /// Evita dos capturas a la vez si se pulsa el atajo repetidamente.
    busy: AtomicBool,
}

#[derive(Clone, Serialize)]
struct Loading {
    text: String,
}

#[derive(Clone, Serialize)]
struct Failure {
    message: String,
}

// ─── Servidor ──────────────────────────────────────────────────────────────

fn server_error(status: reqwest::StatusCode, body: &str) -> String {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return "El servidor no acepta el token. Revísalo en Ajustes.".into();
    }
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
        .unwrap_or_else(|| format!("El servidor respondió {status}"))
}

fn base_url(state: &AppState) -> Result<String, String> {
    let url = state.settings.lock().unwrap().server_url.trim().trim_end_matches('/').to_string();
    if url.is_empty() {
        return Err("Falta la dirección del servidor. Ábrela en Ajustes.".into());
    }
    Ok(url)
}

async fn request_translation(state: &AppState, text: &str) -> Result<Value, String> {
    let url = base_url(state)?;
    let token = credentials::load_token().unwrap_or_default();
    let resp = state
        .http
        .post(format!("{url}/translate"))
        .header("X-App-Token", token)
        .json(&serde_json::json!({ "text": text }))
        .send()
        .await
        .map_err(|e| format!("No se pudo conectar con el servidor: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(server_error(status, &body));
    }
    serde_json::from_str(&body).map_err(|_| "El servidor devolvió algo que no es JSON".into())
}

/// Traduce con /translate/stream y va mandando a la ventanita lo que llega:
/// `popup:partial` con cada campo (ar, translit, es) en cuanto el servidor lo
/// tiene, y `popup:result` con la traducción completa. Si el servidor aún no
/// tiene el endpoint (404), usa /translate de una vez.
async fn stream_translation(state: &AppState, text: &str, popup: &WebviewWindow) -> Result<Value, String> {
    let url = base_url(state)?;
    let token = credentials::load_token().unwrap_or_default();
    let mut resp = state
        .http
        .post(format!("{url}/translate/stream"))
        .header("X-App-Token", token)
        .json(&serde_json::json!({ "text": text }))
        .send()
        .await
        .map_err(|e| format!("No se pudo conectar con el servidor: {e}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return request_translation(state, text).await;
    }
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(server_error(status, &body));
    }

    let mut buf: Vec<u8> = Vec::new();
    loop {
        let chunk = resp.chunk().await.map_err(|e| format!("Se cortó la conexión: {e}"))?;
        let Some(chunk) = chunk else { break };
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let Ok(event) = serde_json::from_slice::<Value>(&line) else { continue };
            match event.get("type").and_then(|t| t.as_str()) {
                Some("partial") => {
                    let _ = popup.emit("popup:partial", event);
                }
                Some("done") => return Ok(event),
                Some("error") => {
                    let msg = event.get("error").and_then(|e| e.as_str()).unwrap_or("Error del servidor");
                    return Err(msg.to_string());
                }
                _ => {}
            }
        }
    }
    Err("El servidor cerró la conexión sin terminar la traducción".into())
}

// ─── Comandos para la ventanita y los ajustes ─────────────────────────────

#[tauri::command]
async fn translate_text(state: State<'_, AppState>, text: String) -> Result<Value, String> {
    request_translation(&state, &text).await
}

/// ¿Parece un MP3? Cabecera ID3 o sincronismo de trama MPEG (0xFFEx).
fn looks_like_mp3(bytes: &[u8]) -> bool {
    bytes.starts_with(b"ID3") || (bytes.len() > 1 && bytes[0] == 0xFF && bytes[1] & 0xE0 == 0xE0)
}

/// Descarga el MP3 (con el token en la cabecera) y lo devuelve en base64.
/// Va en texto y no como bytes crudos para que llegue igual a la ventanita
/// sea cual sea el canal IPC que use WebView2.
#[tauri::command]
async fn fetch_audio(state: State<'_, AppState>, audio_url: String) -> Result<String, String> {
    use base64::Engine;
    let url = base_url(&state)?;
    let token = credentials::load_token().unwrap_or_default();
    let resp = state
        .http
        .get(format!("{url}{audio_url}"))
        .header("X-App-Token", token)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| format!("No se pudo descargar el audio: {e}"))?;
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(server_error(status, &String::from_utf8_lossy(&bytes)));
    }
    if !looks_like_mp3(&bytes) {
        let preview: String = String::from_utf8_lossy(&bytes[..bytes.len().min(120)]).into();
        return Err(format!(
            "El servidor no devolvió un MP3 ({content_type}, {} bytes): {preview}",
            bytes.len()
        ));
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

#[tauri::command]
fn hide_popup(app: AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP) {
        let _ = w.hide();
    }
}

#[tauri::command]
fn open_settings(app: AppHandle) {
    show_settings(&app);
}

#[derive(Serialize)]
struct SettingsView {
    server_url: String,
    shortcut: String,
    has_token: bool,
    autostart: bool,
}

#[tauri::command]
fn get_settings(app: AppHandle, state: State<'_, AppState>) -> SettingsView {
    let s = state.settings.lock().unwrap().clone();
    SettingsView {
        server_url: s.server_url,
        shortcut: s.shortcut,
        has_token: credentials::load_token().is_some(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: String,
    token: Option<String>,
    shortcut: String,
    autostart: bool,
) -> Result<(), String> {
    let shortcut = shortcut.trim().to_string();
    let parsed: Shortcut = shortcut
        .parse()
        .map_err(|_| format!("No entiendo el atajo «{shortcut}». Ejemplo: Ctrl+Alt+E"))?;

    if let Some(t) = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        credentials::save_token(&t)?;
    }

    let gs = app.global_shortcut();
    gs.unregister_all().map_err(|e| e.to_string())?;
    if let Err(e) = gs.register(parsed) {
        // Deja el atajo anterior funcionando si el nuevo está ocupado.
        let old = state.settings.lock().unwrap().shortcut.clone();
        if let Ok(old) = old.parse::<Shortcut>() {
            let _ = gs.register(old);
        }
        return Err(format!("No se pudo usar «{shortcut}» (¿lo usa otro programa?): {e}"));
    }

    let new = Settings { server_url: server_url.trim().to_string(), shortcut };
    new.save(&app)?;
    *state.settings.lock().unwrap() = new;

    let auto = app.autolaunch();
    let _ = if autostart { auto.enable() } else { auto.disable() };
    Ok(())
}

/// Prueba la conexión traduciendo una palabra (la segunda vez sale de la caché).
#[tauri::command]
async fn test_connection(state: State<'_, AppState>) -> Result<String, String> {
    let v = request_translation(&state, "hola").await?;
    Ok(v.get("ar").and_then(|a| a.as_str()).unwrap_or("").to_string())
}

// ─── Atajo: capturar, colocar la ventanita y traducir ─────────────────────

fn place_popup(app: &AppHandle, popup: &WebviewWindow) {
    let Ok(cursor) = app.cursor_position() else { return };
    let size = popup.outer_size().unwrap_or_default();
    let (mut x, mut y) = (cursor.x as i32 + 12, cursor.y as i32 + 18);
    if let Ok(Some(m)) = app.monitor_from_point(cursor.x, cursor.y) {
        let area = m.work_area();
        let (left, top) = (area.position.x, area.position.y);
        let (right, bottom) = (left + area.size.width as i32, top + area.size.height as i32);
        if x + size.width as i32 > right {
            x = right - size.width as i32 - 8;
        }
        if y + size.height as i32 > bottom {
            // Sin sitio debajo: encima del cursor.
            y = cursor.y as i32 - size.height as i32 - 12;
        }
        x = x.max(left + 8);
        y = y.max(top + 8);
    }
    let _ = popup.set_position(PhysicalPosition::new(x, y));
}

fn run_translation(app: AppHandle, text: Option<String>) {
    let Some(popup) = app.get_webview_window(POPUP) else { return };
    place_popup(&app, &popup);
    let _ = popup.show();
    let _ = popup.set_focus();

    let text = match text.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")) {
        Some(t) if !t.is_empty() => t,
        _ => {
            let _ = popup.emit(
                "popup:error",
                Failure { message: "No he encontrado texto seleccionado. Selecciónalo y vuelve a pulsar el atajo.".into() },
            );
            return;
        }
    };
    if text.chars().count() > MAX_CHARS {
        let _ = popup.emit(
            "popup:error",
            Failure { message: format!("Has seleccionado {} caracteres; el máximo es {MAX_CHARS}. Prueba con una frase.", text.chars().count()) },
        );
        return;
    }

    let _ = popup.emit("popup:loading", Loading { text: text.clone() });
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        match stream_translation(&state, &text, &popup).await {
            Ok(v) => {
                let _ = popup.emit("popup:result", v);
            }
            Err(message) => {
                let _ = popup.emit("popup:error", Failure { message });
            }
        }
    });
}

fn on_shortcut(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    // La captura espera a que sueltes las teclas y al portapapeles: fuera del
    // hilo principal para no congelar la bandeja.
    std::thread::spawn(move || {
        let text = capture::selected_text();
        app.state::<AppState>().busy.store(false, Ordering::SeqCst);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || run_translation(handle, text));
    });
}

fn translate_clipboard(app: &AppHandle) {
    let text = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok());
    run_translation(app.clone(), text);
}

fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS) {
        let _ = w.emit("settings:refresh", ());
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

// ─── Arranque ──────────────────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_settings(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        on_shortcut(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = Settings::load(&handle);
            let http = reqwest::Client::builder()
                .timeout(Duration::from_secs(45))
                .build()
                .expect("cliente HTTP");

            if let Ok(sc) = settings.shortcut.parse::<Shortcut>() {
                if let Err(e) = handle.global_shortcut().register(sc) {
                    eprintln!("No se pudo registrar el atajo {}: {e}", settings.shortcut);
                }
            }
            let first_run = settings.server_url.is_empty() || credentials::load_token().is_none();
            app.manage(AppState { settings: Mutex::new(settings), http, busy: AtomicBool::new(false) });

            let translate = MenuItem::with_id(app, "clipboard", "Traducir el portapapeles", true, None::<&str>)?;
            let prefs = MenuItem::with_id(app, "settings", "Ajustes…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&translate, &prefs, &sep, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Traductor al egipcio")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "clipboard" => translate_clipboard(app),
                    "settings" => show_settings(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            if first_run {
                show_settings(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // La ventanita se va al hacer clic fuera, como un menú.
            WindowEvent::Focused(false) if window.label() == POPUP => {
                let _ = window.hide();
            }
            // Cerrar cualquier ventana solo la esconde: la app sigue en la bandeja.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            translate_text,
            fetch_audio,
            hide_popup,
            open_settings,
            get_settings,
            save_settings,
            test_connection,
        ])
        .run(tauri::generate_context!())
        .expect("error al arrancar la app");
}
