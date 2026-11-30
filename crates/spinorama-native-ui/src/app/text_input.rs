use gpui::IntoElement;
#[cfg(any(target_os = "android", target_os = "ios"))]
use gpui::{InteractiveElement, MouseButton, ParentElement, Styled, div};
use gpui_ui_kit::{Input, SearchBar};

pub(super) fn with_software_keyboard(input: Input) -> impl IntoElement {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let input = input.on_edit_end(|_, _, _| {
            #[cfg(target_os = "android")]
            gpui_android::hide_keyboard();
            #[cfg(target_os = "ios")]
            gpui_ios::hide_keyboard();
        });
        // A focused input can stay focused after the system dismisses its keyboard.
        // Handle the tap as well as the initial focus.
        div()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, _| {
                #[cfg(target_os = "android")]
                gpui_android::show_keyboard();
                #[cfg(target_os = "ios")]
                gpui_ios::show_keyboard();
            })
            .child(input)
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    input
}

/// Same mobile software-keyboard treatment for a toolkit SearchBar
/// (its embedded Input blurs on Enter, which dismisses the keyboard).
pub(super) fn with_software_keyboard_search(search: SearchBar) -> impl IntoElement {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        div()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, _| {
                #[cfg(target_os = "android")]
                gpui_android::show_keyboard();
                #[cfg(target_os = "ios")]
                gpui_ios::show_keyboard();
            })
            .child(search)
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    search
}
