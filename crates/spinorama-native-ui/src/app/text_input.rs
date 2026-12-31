use gpui::IntoElement;
#[cfg(any(target_os = "android", target_os = "ios", target_family = "wasm"))]
use gpui::{InteractiveElement, MouseButton, ParentElement, Styled, div};
use gpui_ui_kit::{Input, SearchBar};

#[cfg(target_family = "wasm")]
fn web_ime_element() -> Option<web_sys::HtmlElement> {
    use wasm_bindgen::JsCast as _;
    web_sys::window()?
        .document()?
        .query_selector("textarea")
        .ok()??
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

#[cfg(target_family = "wasm")]
fn show_web_keyboard(inputmode: &str, enterkeyhint: &str) {
    if let Some(el) = web_ime_element() {
        let _ = el.set_attribute("inputmode", inputmode);
        let _ = el.set_attribute("enterkeyhint", enterkeyhint);
        let options = web_sys::FocusOptions::new();
        options.set_prevent_scroll(true);
        let _ = el.focus_with_options(&options);
    }
}

#[cfg(target_family = "wasm")]
pub(super) fn hide_web_keyboard() {
    if let Some(el) = web_ime_element() {
        let _ = el.blur();
    }
}

fn with_software_keyboard_mode(input: Input, _inputmode: &'static str) -> impl IntoElement {
    #[cfg(any(target_os = "android", target_os = "ios", target_family = "wasm"))]
    {
        let input = input.on_edit_end(|_, _, _| {
            #[cfg(target_os = "android")]
            gpui_android::hide_keyboard();
            #[cfg(target_os = "ios")]
            gpui_ios::hide_keyboard();
            #[cfg(target_family = "wasm")]
            hide_web_keyboard();
        });
        // A focused input can stay focused after the system dismisses its keyboard.
        // Handle the tap as well as the initial focus.
        div()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                #[cfg(target_os = "android")]
                gpui_android::show_keyboard();
                #[cfg(target_os = "ios")]
                gpui_ios::show_keyboard();
                #[cfg(target_family = "wasm")]
                show_web_keyboard(_inputmode, "done");
            })
            .child(input)
    }
    #[cfg(not(any(target_os = "android", target_os = "ios", target_family = "wasm")))]
    input
}

pub(super) fn with_software_keyboard(input: Input) -> impl IntoElement {
    with_software_keyboard_mode(input, "text")
}

/// Mobile software-keyboard wrapper for numeric inputs (`inputmode="decimal"` on WASM).
pub(super) fn with_software_keyboard_numeric(input: Input) -> impl IntoElement {
    with_software_keyboard_mode(input, "decimal")
}

/// Same mobile software-keyboard treatment for a toolkit SearchBar
/// (its embedded Input blurs on Enter, which dismisses the keyboard).
pub(super) fn with_software_keyboard_search(search: SearchBar) -> impl IntoElement {
    // On WASM, the bundled embedded font lacks the default emoji magnifying glass
    // glyph used by SearchBar; hide it so no missing-glyph box appears.
    #[cfg(target_family = "wasm")]
    let search = search.show_icon(false);
    #[cfg(any(target_os = "android", target_os = "ios", target_family = "wasm"))]
    {
        div()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, _| {
                #[cfg(target_os = "android")]
                gpui_android::show_keyboard();
                #[cfg(target_os = "ios")]
                gpui_ios::show_keyboard();
                #[cfg(target_family = "wasm")]
                show_web_keyboard("search", "search");
            })
            .child(search)
    }
    #[cfg(not(any(target_os = "android", target_os = "ios", target_family = "wasm")))]
    search
}
