//! Command-line entry point for offline Spinorama image rendering.
#![cfg_attr(target_family = "wasm", no_main)]

#[cfg(not(target_family = "wasm"))]
fn main() {
    spinorama_native_ui::main_entry();
}
