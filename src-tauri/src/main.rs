// Sin consola en Windows al compilar en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    arab_translator_lib::run()
}
