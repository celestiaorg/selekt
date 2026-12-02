// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Ok(password) = std::env::var(app_lib::ASKPASS_ENV) {
        println!("{password}");
        return;
    }
    app_lib::run();
}
