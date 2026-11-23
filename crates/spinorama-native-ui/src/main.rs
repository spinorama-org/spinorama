//! Spinorama desktop viewer binary (macOS/Linux/Windows).
//! All logic lives in the `spinorama_native_ui` library.
#![cfg_attr(target_family = "wasm", no_main)]

#[cfg(not(target_family = "wasm"))]
fn main() {
    spinorama_native_ui::main_entry();
}
