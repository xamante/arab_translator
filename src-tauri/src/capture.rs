//! Captura del texto seleccionado en cualquier programa.
//!
//! No hay una forma universal de leer la selección de otra aplicación, así
//! que se hace lo mismo que haría una persona: Ctrl+C. Antes se espera a que
//! sueltes las teclas del atajo (si no, Windows recibiría Ctrl+Alt+C), y
//! después se devuelve al portapapeles el texto que tenía.

use std::thread::sleep;
use std::time::{Duration, Instant};

use enigo::{Direction, Enigo, Key, Keyboard, Settings};

#[cfg(windows)]
fn modifiers_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        // SAFETY: llamada Win32 sin punteros.
        .any(|vk| unsafe { GetAsyncKeyState(*vk as i32) } as u16 & 0x8000 != 0)
}

#[cfg(not(windows))]
fn modifiers_down() -> bool {
    false
}

#[cfg(windows)]
fn clipboard_seq() -> u32 {
    // SAFETY: llamada Win32 sin argumentos.
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

#[cfg(not(windows))]
fn clipboard_seq() -> u32 {
    0
}

fn send_copy() -> Result<(), String> {
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    enigo.key(Key::Control, Direction::Press).map_err(|e| e.to_string())?;
    let r = enigo.key(Key::Unicode('c'), Direction::Click);
    enigo.key(Key::Control, Direction::Release).map_err(|e| e.to_string())?;
    r.map_err(|e| e.to_string())
}

/// Devuelve el texto seleccionado, o None si no había nada que copiar.
pub fn selected_text() -> Option<String> {
    let start = Instant::now();
    while modifiers_down() && start.elapsed() < Duration::from_millis(1500) {
        sleep(Duration::from_millis(15));
    }

    let mut clipboard = arboard::Clipboard::new().ok()?;
    let previous = clipboard.get_text().ok();
    let before = clipboard_seq();

    send_copy().ok()?;

    // Espera a que el programa de origen ponga la selección en el portapapeles.
    let start = Instant::now();
    let mut changed = false;
    while start.elapsed() < Duration::from_millis(600) {
        sleep(Duration::from_millis(20));
        if cfg!(windows) && clipboard_seq() != before {
            changed = true;
            break;
        }
    }
    if !cfg!(windows) {
        changed = true;
    }
    if !changed {
        return None; // no había selección: el portapapeles no cambió
    }
    sleep(Duration::from_millis(30));
    let text = clipboard.get_text().ok();

    if let Some(prev) = previous {
        let _ = clipboard.set_text(prev);
    }
    text.filter(|t| !t.trim().is_empty())
}
