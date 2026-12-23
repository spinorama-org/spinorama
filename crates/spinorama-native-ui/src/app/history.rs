//! Browser-style chronological Back / Forward navigation history.

use super::SpinoramaApp;
use super::navigation::Page;
use super::product_workspace::Section;
use crate::catalog::MeasurementRef;
use crate::comparison::Presentation;
use gpui::{Context, Keystroke, Window};

const MAX_HISTORY: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HistoryShortcut {
    Back,
    Forward,
}

/// Match browser-standard Back/Forward keyboard shortcuts.
///
/// - macOS: `Cmd+[` / `Cmd+]` always; `Cmd+Left` / `Cmd+Right` when not editing text.
/// - Windows/Linux: `Alt+Left` / `Alt+Right` when not editing text.
pub(super) fn history_shortcut(
    keystroke: &Keystroke,
    text_input_focused: bool,
) -> Option<HistoryShortcut> {
    let m = &keystroke.modifiers;
    if cfg!(target_os = "macos") {
        if m.platform && !m.control && !m.alt && !m.shift {
            match keystroke.key.as_str() {
                "[" => return Some(HistoryShortcut::Back),
                "]" => return Some(HistoryShortcut::Forward),
                "left" if !text_input_focused => return Some(HistoryShortcut::Back),
                "right" if !text_input_focused => return Some(HistoryShortcut::Forward),
                _ => {}
            }
        }
    } else if m.alt && !m.platform && !m.control && !m.shift && !text_input_focused {
        match keystroke.key.as_str() {
            "left" => return Some(HistoryShortcut::Back),
            "right" => return Some(HistoryShortcut::Forward),
            _ => {}
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HistoryEntry {
    pub(super) page: Page,
    pub(super) detail: HistoryDetail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum HistoryDetail {
    Plain,
    Speaker {
        speaker: String,
        version: Option<String>,
        graph: usize,
        section: Section,
        expanded: bool,
    },
    Headphone {
        name: String,
        section: Section,
        expanded: bool,
    },
    Compare {
        selections: [Option<MeasurementRef>; 2],
        graph: &'static str,
        presentation: Presentation,
        difference_open: bool,
        expanded: bool,
    },
    Similar {
        reference: Option<String>,
        graph: &'static str,
    },
}

#[derive(Default)]
pub(super) struct NavigationHistory {
    back: Vec<HistoryEntry>,
    forward: Vec<HistoryEntry>,
    restoring: bool,
}

impl NavigationHistory {
    pub(super) fn push(&mut self, entry: HistoryEntry) {
        if self.restoring {
            return;
        }
        if self.back.last() == Some(&entry) {
            return;
        }
        self.forward.clear();
        if self.back.len() >= MAX_HISTORY {
            self.back.remove(0);
        }
        self.back.push(entry);
    }

    pub(super) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(super) fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub(super) fn pop_back(&mut self, current: HistoryEntry) -> Option<HistoryEntry> {
        let target = self.back.pop()?;
        if self.forward.last() != Some(&current) {
            if self.forward.len() >= MAX_HISTORY {
                self.forward.remove(0);
            }
            self.forward.push(current);
        }
        Some(target)
    }

    pub(super) fn pop_forward(&mut self, current: HistoryEntry) -> Option<HistoryEntry> {
        let target = self.forward.pop()?;
        if self.back.last() != Some(&current) {
            if self.back.len() >= MAX_HISTORY {
                self.back.remove(0);
            }
            self.back.push(current);
        }
        Some(target)
    }
}

impl SpinoramaApp {
    pub(super) fn capture_history_entry(&self) -> HistoryEntry {
        let detail = match self.page {
            Page::Speaker | Page::SpeakerInfo | Page::GraphGallery => {
                if let Some(speaker) = self.selected_speaker.clone() {
                    HistoryDetail::Speaker {
                        speaker,
                        version: self.selected_version.clone(),
                        graph: self.selected_graph_index,
                        section: self.speaker_section,
                        expanded: self.product_chart_expanded,
                    }
                } else {
                    HistoryDetail::Plain
                }
            }
            Page::HeadphoneDetail => {
                if let Some(name) = self.headphones.selected_name() {
                    HistoryDetail::Headphone {
                        name,
                        section: self.headphone_section,
                        expanded: self.product_chart_expanded,
                    }
                } else {
                    HistoryDetail::Plain
                }
            }
            Page::Compare => HistoryDetail::Compare {
                selections: self.compare.selections.clone(),
                graph: self.compare.graph,
                presentation: self.compare.presentation,
                difference_open: self.compare.difference_open,
                expanded: self.compare.expanded,
            },
            Page::Similar => HistoryDetail::Similar {
                reference: self.similar.reference.clone(),
                graph: self.similar.graph,
            },
            _ => HistoryDetail::Plain,
        };
        HistoryEntry {
            page: self.page,
            detail,
        }
    }

    pub(super) fn record_history(&mut self) {
        let entry = self.capture_history_entry();
        self.history.push(entry);
    }

    pub(super) fn history_back(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let current = self.capture_history_entry();
        let Some(target) = self.history.pop_back(current) else {
            return;
        };
        self.restore_history_entry(target, cx);
    }

    pub(super) fn history_forward(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let current = self.capture_history_entry();
        let Some(target) = self.history.pop_forward(current) else {
            return;
        };
        self.restore_history_entry(target, cx);
    }

    fn restore_history_entry(&mut self, entry: HistoryEntry, cx: &mut Context<Self>) {
        self.history.restoring = true;
        self.close_display_panel();
        self.graph_dropdown_open = false;
        self.close_comparison_picker();

        match entry.detail {
            HistoryDetail::Speaker {
                speaker,
                version,
                graph,
                section,
                expanded,
            } => {
                let speaker_changed = self.selected_speaker.as_deref() != Some(speaker.as_str());
                let version_changed = version.is_some() && self.selected_version != version;
                let graph_changed = self.selected_graph_index != graph;
                self.page = entry.page;
                self.speaker_section = section;
                self.product_chart_expanded = expanded;
                if speaker_changed {
                    self.selected_graph_index = graph;
                    self.select_speaker(speaker, cx);
                    if let Some(version) = version {
                        self.select_measurement_version(&version, cx);
                    }
                } else if version_changed {
                    self.selected_graph_index = graph;
                    if let Some(version) = version {
                        self.select_measurement_version(&version, cx);
                    }
                } else if graph_changed {
                    self.selected_graph_index = graph;
                    self.load_speaker_data(cx);
                }
            }
            HistoryDetail::Headphone {
                name,
                section,
                expanded,
            } => {
                let changed = self.headphones.selected_name().as_deref() != Some(name.as_str());
                self.page = entry.page;
                self.headphone_section = section;
                self.product_chart_expanded = expanded;
                if changed {
                    self.open_headphone(name, cx);
                }
            }
            HistoryDetail::Compare {
                selections,
                graph,
                presentation,
                difference_open,
                expanded,
            } => {
                let changed = self.compare.selections != selections || self.compare.graph != graph;
                self.page = Page::Compare;
                self.compare.selections = selections;
                self.compare.graph = graph;
                self.compare.presentation = presentation;
                self.compare.difference_open = difference_open;
                self.compare.expanded = expanded;
                if changed {
                    self.compare.clear_result();
                    self.load_comparison(cx);
                }
            }
            HistoryDetail::Similar { reference, graph } => {
                self.page = Page::Similar;
                self.similar.reference = reference;
                self.similar.graph = graph;
            }
            HistoryDetail::Plain => {
                self.page = entry.page;
            }
        }

        self.history.restoring = false;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn plain(page: Page) -> HistoryEntry {
        HistoryEntry {
            page,
            detail: HistoryDetail::Plain,
        }
    }

    fn speaker_plot(speaker: &str, graph: usize) -> HistoryEntry {
        HistoryEntry {
            page: Page::Speaker,
            detail: HistoryDetail::Speaker {
                speaker: speaker.into(),
                version: Some("asr".into()),
                graph,
                section: Section::Graphs,
                expanded: false,
            },
        }
    }

    #[test]
    fn back_and_forward_round_trip_pages_and_plots() {
        let mut history = NavigationHistory::default();
        assert!(!history.can_go_back());
        assert!(!history.can_go_forward());

        history.push(plain(Page::Browse));
        history.push(speaker_plot("KEF R3", 0));
        // Duplicate push is ignored.
        history.push(speaker_plot("KEF R3", 0));
        assert!(history.can_go_back());
        assert!(!history.can_go_forward());

        let current = speaker_plot("KEF R3", 3);
        let prev = history.pop_back(current.clone()).unwrap();
        assert_eq!(prev, speaker_plot("KEF R3", 0));
        assert!(history.can_go_forward());

        let prev2 = history.pop_back(prev).unwrap();
        assert_eq!(prev2, plain(Page::Browse));
        assert!(!history.can_go_back());

        let fwd = history.pop_forward(prev2).unwrap();
        assert_eq!(fwd, speaker_plot("KEF R3", 0));
        let fwd2 = history.pop_forward(fwd).unwrap();
        assert_eq!(fwd2, current);
        assert!(!history.can_go_forward());
    }

    #[test]
    fn new_navigation_clears_forward_stack_and_caps_back_stack() {
        let mut history = NavigationHistory::default();
        history.push(plain(Page::Browse));
        let _ = history.pop_back(speaker_plot("KEF R3", 0));
        assert!(history.can_go_forward());

        history.push(speaker_plot("Genelec 8341A", 1));
        assert!(!history.can_go_forward());

        for i in 0..(MAX_HISTORY + 15) {
            history.push(speaker_plot("KEF R3", i));
        }
        assert_eq!(history.back.len(), MAX_HISTORY);
    }

    #[test]
    fn browser_shortcuts_respect_platform_and_text_focus() {
        let ks = |key: &str, modifiers: Modifiers| Keystroke {
            modifiers,
            key: key.into(),
            key_char: None,
        };
        if cfg!(target_os = "macos") {
            let cmd = Modifiers {
                platform: true,
                ..Modifiers::default()
            };
            assert_eq!(
                history_shortcut(&ks("[", cmd), false),
                Some(HistoryShortcut::Back)
            );
            assert_eq!(
                history_shortcut(&ks("]", cmd), false),
                Some(HistoryShortcut::Forward)
            );
            assert_eq!(
                history_shortcut(&ks("[", cmd), true),
                Some(HistoryShortcut::Back)
            );
            assert_eq!(
                history_shortcut(&ks("left", cmd), false),
                Some(HistoryShortcut::Back)
            );
            assert_eq!(
                history_shortcut(&ks("right", cmd), false),
                Some(HistoryShortcut::Forward)
            );
            assert_eq!(history_shortcut(&ks("left", cmd), true), None);
            assert_eq!(history_shortcut(&ks("right", cmd), true), None);
        } else {
            let alt = Modifiers {
                alt: true,
                ..Modifiers::default()
            };
            assert_eq!(
                history_shortcut(&ks("left", alt), false),
                Some(HistoryShortcut::Back)
            );
            assert_eq!(
                history_shortcut(&ks("right", alt), false),
                Some(HistoryShortcut::Forward)
            );
            assert_eq!(history_shortcut(&ks("left", alt), true), None);
        }
    }
}
