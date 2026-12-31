//! Centralized single-overlay invariant and unified dismissal for `SpinoramaApp`.
//!
//! At most one transient popover, menu, dropdown, or modal overlay may be open
//! at a time (with an option `Select` dropdown allowed as a child of an open
//! Display panel). Navigation, Escape, and Android Back all route through the
//! same dismissal helpers here.

use super::SpinoramaApp;
use super::navigation::{Page, dismiss_text_input};
use crate::types::OptionMenu;
use gpui::{Context, Point, Window};
use gpui_ui_kit::Button;

/// Identifies the currently active top-level overlay on `SpinoramaApp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) enum ActiveOverlay {
    AnalysisSelect,
    DisplayCurves,
    DisplayPanel,
    GraphDropdown,
    OptionDropdown(OptionMenu),
    CommandPalette,
    RootMenu,
    GraphSearch,
    ExpandedEqGraph,
    MeasurementPicker,
    ComparePicker,
    HeaderDropdown,
    CatalogSource,
    #[cfg(not(target_family = "wasm"))]
    UpdateDialog,
}

impl SpinoramaApp {
    /// Returns the highest-priority currently open overlay, if any.
    #[allow(dead_code)]
    pub(super) fn active_overlay(&self) -> Option<ActiveOverlay> {
        if self.analysis.picker_open() {
            return Some(ActiveOverlay::AnalysisSelect);
        }
        if self.display_open {
            return Some(if self.display_curves_open {
                ActiveOverlay::DisplayCurves
            } else {
                ActiveOverlay::DisplayPanel
            });
        }
        if let Some(menu) = self.options_menu_open {
            return Some(ActiveOverlay::OptionDropdown(menu));
        }
        if self.graph_dropdown_open {
            return Some(ActiveOverlay::GraphDropdown);
        }
        if self.palette_open {
            return Some(ActiveOverlay::CommandPalette);
        }
        if self.root_menu_open {
            return Some(ActiveOverlay::RootMenu);
        }
        if self.graph_search.is_some() {
            return Some(ActiveOverlay::GraphSearch);
        }
        if self.expanded_eq_graph.is_some() {
            return Some(ActiveOverlay::ExpandedEqGraph);
        }
        if self.measurement_query.is_some() {
            return Some(ActiveOverlay::MeasurementPicker);
        }
        if self.speaker_dropdown_open || self.version_dropdown_open || self.section_dropdown_open {
            return Some(ActiveOverlay::HeaderDropdown);
        }
        if self.catalog_source_open {
            return Some(ActiveOverlay::CatalogSource);
        }
        #[cfg(not(target_family = "wasm"))]
        if self.update.popup_open {
            return Some(ActiveOverlay::UpdateDialog);
        }
        if matches!(self.page, Page::Compare | Page::Similar) && self.compare.picker.is_some() {
            return Some(ActiveOverlay::ComparePicker);
        }
        None
    }

    /// Reports whether any transient popover, dropdown, or menu is open.
    #[cfg(any(test, target_os = "android"))]
    pub(super) fn has_transient_overlay(&self) -> bool {
        self.display_open
            || self.graph_dropdown_open
            || self.options_menu_open.is_some()
            || self.root_menu_open
            || self.palette_open
            || self.speaker_dropdown_open
            || self.version_dropdown_open
            || self.section_dropdown_open
            || self.catalog_source_open
            || self.analysis.picker_open()
    }

    /// Reports whether any overlay (transient or full-screen modal) can be dismissed.
    #[cfg(any(test, target_os = "android"))]
    pub(super) fn has_dismissible_overlay(&self) -> bool {
        #[cfg(not(target_family = "wasm"))]
        let update_open = self.update.popup_open;
        #[cfg(target_family = "wasm")]
        let update_open = false;
        self.has_transient_overlay()
            || update_open
            || self.expanded_eq_graph.is_some()
            || self.graph_search.is_some()
            || self.measurement_query.is_some()
            || (matches!(self.page, Page::Compare | Page::Similar) && self.compare.picker.is_some())
    }

    /// Closes all transient popovers, dropdowns, and menus synchronously.
    ///
    /// Preserves inline panels (`compare.controls_open`) and full-screen modals
    /// unless [`Self::close_all_overlays`] is called.
    pub(super) fn close_transient_overlays(&mut self) {
        self.close_display_panel();
        self.graph_dropdown_open = false;
        self.root_menu_open = false;
        self.palette_open = false;
        self.speaker_dropdown_open = false;
        self.version_dropdown_open = false;
        self.section_dropdown_open = false;
        self.catalog_source_open = false;
        self.menu_highlight = None;
        self.close_analysis_select();
        self.close_comparison_picker();
    }

    /// Closes every transient and modal overlay and dismisses software keyboard
    /// input (used on route transitions).
    pub(super) fn close_all_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_transient_overlays();
        self.graph_search = None;
        self.measurement_query = None;
        self.expanded_eq_graph = None;
        #[cfg(not(target_family = "wasm"))]
        {
            self.update.popup_open = false;
        }
        self.palette_return_focus = None;
        dismiss_text_input(window, cx);
    }

    /// Toggles the contextual navigation/actions menu while enforcing mutual
    /// exclusion with every other transient overlay.
    pub(super) fn toggle_root_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dismiss_text_input(window, cx);
        if self.list_panel_open() {
            self.discard_filter_drafts();
        }
        if self.root_menu_open {
            self.root_menu_open = false;
        } else {
            self.close_transient_overlays();
            self.root_menu_open = true;
            window.focus(&Button::focus_handle_for("navigation-menu-popup", cx), cx);
        }
    }

    /// Opens the Display options popover (or Curves picker), closing any
    /// conflicting transient overlays and Compare's inline Options drawer.
    pub(super) fn open_display_panel(&mut self, curves: bool) {
        self.close_transient_overlays();
        self.display_open = true;
        self.display_curves_open = curves;
        if !curves {
            self.compare.controls_open = false;
            self.settings.notice = None;
        }
        self.curves_scroll.set_offset(Point::default());
    }

    /// Opens or closes the graph picker dropdown while closing conflicting
    /// overlays on open.
    pub(super) fn set_graph_dropdown_open(&mut self, open: bool) {
        if open {
            self.close_transient_overlays();
            self.graph_dropdown_open = true;
        } else {
            self.graph_dropdown_open = false;
        }
    }

    /// Opens an options-bar or Display-panel `Select` dropdown while closing
    /// conflicting top-level overlays (preserving an open Display panel that
    /// hosts the dropdown).
    pub(super) fn open_option_menu(&mut self, menu: OptionMenu) {
        self.graph_dropdown_open = false;
        self.root_menu_open = false;
        self.palette_open = false;
        self.speaker_dropdown_open = false;
        self.version_dropdown_open = false;
        self.section_dropdown_open = false;
        self.catalog_source_open = false;
        self.close_analysis_select();
        self.close_comparison_picker();
        self.options_menu_open = Some(menu);
        self.menu_highlight = Some(self.option_current_index(menu));
    }

    /// Dismisses the highest-priority open overlay, returning `true` if one was
    /// closed. Used by Android Back and Escape key handlers.
    #[cfg(any(test, target_os = "android"))]
    pub(super) fn dismiss_top_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.analysis.picker_open() {
            self.close_analysis_select();
            cx.notify();
            return true;
        }
        if self.display_open {
            self.close_display_panel();
            cx.notify();
            return true;
        }
        if self.options_menu_open.is_some() {
            self.options_menu_open = None;
            cx.notify();
            return true;
        }
        if self.graph_dropdown_open {
            self.graph_dropdown_open = false;
            cx.notify();
            return true;
        }
        if self.palette_open {
            self.close_command_palette(window, cx);
            return true;
        }
        if self.root_menu_open {
            self.close_root_menu(window, cx);
            return true;
        }
        if self.graph_search.is_some() {
            self.close_graph_search(window, cx);
            return true;
        }
        if self.expanded_eq_graph.is_some() {
            self.close_expanded_eq_graph(window, cx);
            return true;
        }
        #[cfg(not(target_family = "wasm"))]
        if self.update.popup_open {
            self.update.popup_open = false;
            cx.notify();
            return true;
        }
        if self.measurement_query.is_some() {
            self.close_measurement_picker(window, cx);
            return true;
        }
        if self.speaker_dropdown_open
            || self.version_dropdown_open
            || self.section_dropdown_open
            || self.catalog_source_open
        {
            self.speaker_dropdown_open = false;
            self.version_dropdown_open = false;
            self.section_dropdown_open = false;
            self.catalog_source_open = false;
            cx.notify();
            return true;
        }
        if matches!(self.page, Page::Compare | Page::Similar) && self.close_comparison_picker() {
            dismiss_text_input(window, cx);
            cx.notify();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::ActiveOverlay;
    use crate::app::navigation::Page;
    use crate::app::test_harness::TestAppBuilder;
    use crate::types::OptionMenu;
    use gpui::{TestAppContext, px, size};

    #[gpui::test]
    async fn opening_one_transient_overlay_closes_conflicting_overlays(cx: &mut TestAppContext) {
        let (window, mut cx) = TestAppBuilder::new().speaker_cea2034(cx);
        cx.simulate_resize(size(px(390.0), px(844.0)));
        cx.run_until_parked();

        window
            .update(&mut cx, |app, window, cx| {
                // Open Display panel -> only DisplayPanel is active.
                app.open_display_panel(false);
                assert_eq!(app.active_overlay(), Some(ActiveOverlay::DisplayPanel));
                assert!(app.display_open);
                assert!(!app.root_menu_open);

                // Opening RootMenu must close DisplayPanel.
                app.toggle_root_menu(window, cx);
                assert_eq!(app.active_overlay(), Some(ActiveOverlay::RootMenu));
                assert!(app.root_menu_open);
                assert!(!app.display_open);

                // Opening GraphDropdown must close RootMenu.
                app.set_graph_dropdown_open(true);
                assert_eq!(app.active_overlay(), Some(ActiveOverlay::GraphDropdown));
                assert!(app.graph_dropdown_open);
                assert!(!app.root_menu_open);

                // Opening DisplayCurves must close GraphDropdown.
                app.open_display_panel(true);
                assert_eq!(app.active_overlay(), Some(ActiveOverlay::DisplayCurves));
                assert!(app.display_open && app.display_curves_open);
                assert!(!app.graph_dropdown_open);

                // Opening CommandPalette must close DisplayCurves.
                app.toggle_command_palette(window, cx);
                assert_eq!(app.active_overlay(), Some(ActiveOverlay::CommandPalette));
                assert!(app.palette_open);
                assert!(!app.display_open);

                // Opening option dropdown must close CommandPalette.
                app.open_option_menu(OptionMenu::Palette);
                assert_eq!(
                    app.active_overlay(),
                    Some(ActiveOverlay::OptionDropdown(OptionMenu::Palette))
                );
                assert!(!app.palette_open);

                // dismiss_top_overlay clears it cleanly.
                assert!(app.dismiss_top_overlay(window, cx));
                assert_eq!(app.active_overlay(), None);
                assert!(!app.has_dismissible_overlay());

                // Opening an option dropdown inside an open Display panel keeps Display open.
                app.open_display_panel(false);
                app.open_option_menu(OptionMenu::Smooth);
                assert!(app.display_open);
                assert_eq!(app.options_menu_open, Some(OptionMenu::Smooth));
                assert!(app.dismiss_top_overlay(window, cx));
                assert!(!app.display_open);
                assert_eq!(app.options_menu_open, None);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn system_back_dismisses_active_overlay_before_navigating_away(cx: &mut TestAppContext) {
        let (window, mut cx) = TestAppBuilder::new().speaker_cea2034(cx);
        cx.simulate_resize(size(px(390.0), px(844.0)));
        cx.run_until_parked();

        window
            .update(&mut cx, |app, window, cx| {
                assert_eq!(app.page, Page::Speaker);
                app.open_display_panel(false);
                assert!(app.has_dismissible_overlay());

                // First system_back closes the overlay without leaving Speaker.
                app.system_back(window, cx);
                assert_eq!(app.page, Page::Speaker);
                assert!(!app.display_open);
                assert_eq!(app.active_overlay(), None);

                // Second system_back navigates away from Speaker.
                app.system_back(window, cx);
                assert_ne!(app.page, Page::Speaker);
            })
            .unwrap();
    }
}
