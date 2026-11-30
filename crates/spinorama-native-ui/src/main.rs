//! Spinorama viewer for desktop and WebAssembly.
//! All logic lives in the `spinorama_native_ui` library.
#![cfg_attr(target_family = "wasm", no_main)]

#[cfg(not(target_family = "wasm"))]
fn main() {
    spinorama_native_ui::main_entry();
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_miniapp::web_init();
    spinorama_native_ui::run_app();
}
