use super::SpinoramaApp;
use super::headphones::HeadphoneList;
use super::icons::WebsiteIcon;
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::eq::EqKind;
use crate::speaker_search::SpeakerSearch;
use crate::types::{LoadState, PlotSection};
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, Edges, ElementId, FontWeight, Image,
    MouseButton, ObjectFit, Pixels, Point, Role, ScrollStrategy, Stateful, UniformListDecoration,
    UniformListScrollHandle, WeakEntity, Window, div, img, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{
    Button, ButtonSize, ButtonVariant, IconButton, Input, Pagination, SearchBar, Spinner,
    SpinnerSize,
};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

// Keep the navigation row tall enough for its touch controls.
pub(super) const TOOLBAR_HEIGHT: f32 = 52.0;

pub(super) fn product_result_row(
    id: &'static str,
    index: usize,
    title: String,
    details: String,
    cx: &App,
    open: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> Div {
    let theme = cx.theme();
    let click = open.clone();
    let accessible = open.clone();
    div().h(px(TOOLBAR_HEIGHT + 16.0)).pb_1().child(
        div()
            .id((id, index))
            .debug_selector(move || format!("{id}-{index}"))
            .role(Role::Button)
            .aria_label(format!("{title}. {details}"))
            .tab_index(0)
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
            .px_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .cursor_pointer()
            .hover(|el| el.bg(theme.surface_hover))
            .focus(|el| el.border_color(theme.focus_ring))
            .on_click(move |_, window, cx| click(window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                accessible(window, cx)
            })
            .on_key_down(move |event, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                    open(window, cx);
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .truncate()
                    .text_color(theme.text_secondary)
                    .child(details),
            ),
    )
}

// Leave room for the page's two-column layouts and the full sidebar labels.
pub(super) const SIDEBAR_WIDTH: f32 = 196.0;
pub(super) const SIDEBAR_MIN_WIDTH: f32 = 1120.0;
pub(super) const SIDEBAR_MIN_HEIGHT: f32 = 480.0;

pub(super) fn dismiss_text_input(window: &mut Window, cx: &mut App) {
    window.blur(cx);
    #[cfg(target_os = "android")]
    gpui_android::hide_keyboard();
    #[cfg(target_os = "ios")]
    gpui_ios::hide_keyboard();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    window.dismiss_virtual_keyboard();
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Page {
    Browse,
    SpeakerFilters(SpeakerList),
    Speaker,
    SpeakerInfo,
    GraphGallery,
    Compare,
    Similar,
    Explore,
    Ranking,
    RankingMeasurements,
    Statistics,
    EqLibrary,
    EqPreset,
    HeadphoneBrowse,
    HeadphoneRanking,
    HeadphoneFilters(HeadphoneList),
    HeadphoneDetail,
    Settings,
    Help,
    OpenLink,
    LocalMeasurement,
    RoomFit,
}

#[derive(Clone, Copy)]
enum Destination {
    Page(Page),
    Pareto,
    Equalizer(EqKind),
    External(&'static str),
}

#[derive(Clone, Copy)]
struct NavigationItem {
    id: &'static str,
    /// Monochrome text glyph mirroring the website menu icons
    /// (house, scales, table, gear...), in widely covered ranges.
    icon: &'static str,
    text: crate::strings::Text,
    destination: Destination,
}

impl NavigationItem {
    const fn page(
        id: &'static str,
        icon: &'static str,
        text: crate::strings::Text,
        page: Page,
    ) -> Self {
        Self {
            id,
            icon,
            text,
            destination: Destination::Page(page),
        }
    }

    const fn external(
        id: &'static str,
        icon: &'static str,
        text: crate::strings::Text,
        url: &'static str,
    ) -> Self {
        Self {
            id,
            icon,
            text,
            destination: Destination::External(url),
        }
    }
}

const BROWSE: NavigationItem = NavigationItem::page(
    "sidebar-browse",
    "\u{2302}",
    crate::strings::Text::Browse,
    Page::Browse,
);
const COMPARE: NavigationItem = NavigationItem::page(
    "open-compare",
    "\u{2696}",
    crate::strings::Text::Compare,
    Page::Compare,
);
const EXPLORE: NavigationItem = NavigationItem::page(
    "open-explore",
    "\u{2630}",
    crate::strings::Text::Explore,
    Page::Explore,
);
const SETTINGS: NavigationItem = NavigationItem::page(
    "open-settings",
    "\u{2699}",
    crate::strings::Text::Settings,
    Page::Settings,
);
const SIMILAR: NavigationItem = NavigationItem::page(
    "explore-similar",
    "\u{2248}",
    crate::strings::Text::SimilarSpeakers,
    Page::Similar,
);
const RANKING: NavigationItem = NavigationItem::page(
    "explore-ranking",
    "\u{25a6}",
    crate::strings::Text::SpeakerRanking,
    Page::Ranking,
);
const STATISTICS: NavigationItem = NavigationItem::page(
    "explore-statistics",
    "\u{03a3}",
    crate::strings::Text::Statistics,
    Page::Statistics,
);
const PARETO: NavigationItem = NavigationItem {
    id: "explore-pareto",
    icon: "\u{2198}",
    text: crate::strings::Text::ParetoValueChart,
    destination: Destination::Pareto,
};
const SPEAKER_EQ: NavigationItem = NavigationItem {
    id: "explore-speaker-eq",
    icon: "\u{223f}",
    text: crate::strings::Text::SpeakerEq,
    destination: Destination::Equalizer(EqKind::Speaker),
};
const HEADPHONES: NavigationItem = NavigationItem::page(
    "explore-headphones",
    "\u{266b}",
    crate::strings::Text::HeadphoneCatalog,
    Page::HeadphoneBrowse,
);
const HEADPHONE_RANKING: NavigationItem = NavigationItem::page(
    "explore-headphone-ranking",
    "\u{25a6}",
    crate::strings::Text::HeadphoneRanking,
    Page::HeadphoneRanking,
);
const HEADPHONE_EQ: NavigationItem = NavigationItem {
    id: "explore-headphone-eq",
    icon: "\u{223f}",
    text: crate::strings::Text::HeadphoneEq,
    destination: Destination::Equalizer(EqKind::Headphone),
};
const ROOM_FIT: NavigationItem = NavigationItem::page(
    "explore-room-fit",
    "\u{25a3}",
    crate::strings::Text::RoomFit,
    Page::RoomFit,
);
const HELP: NavigationItem = NavigationItem::page(
    "explore-help",
    "?",
    crate::strings::Text::HelpAndLinks,
    Page::Help,
);
const WEBSITE: NavigationItem = NavigationItem::external(
    "sidebar-website",
    "\u{2197}",
    crate::strings::Text::Website,
    crate::catalog::SITE,
);
const CODE: NavigationItem = NavigationItem::external(
    "sidebar-code",
    "</>",
    crate::strings::Text::Code,
    "https://github.com/spinorama-org/spinorama",
);
const BUGS: NavigationItem = NavigationItem::external(
    "sidebar-bugs",
    "\u{26a0}",
    crate::strings::Text::Bugs,
    "https://github.com/spinorama-org/spinorama/issues",
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SpeakerList {
    Browse,
    Ranking,
    Equalizer,
}

impl SpeakerList {
    pub(super) fn page(self) -> Page {
        match self {
            Self::Browse => Page::Browse,
            Self::Ranking => Page::Ranking,
            Self::Equalizer => Page::EqLibrary,
        }
    }

    pub(super) fn state(self, app: &SpinoramaApp) -> &SpeakerListState {
        match self {
            Self::Browse => &app.browse,
            Self::Ranking => &app.analysis.ranking,
            Self::Equalizer => &app.eq.speakers,
        }
    }

    pub(super) fn state_mut(self, app: &mut SpinoramaApp) -> &mut SpeakerListState {
        match self {
            Self::Browse => &mut app.browse,
            Self::Ranking => &mut app.analysis.ranking,
            Self::Equalizer => &mut app.eq.speakers,
        }
    }
}

/// Which Browse header panel is open (website-style menus).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BrowsePanel {
    Filters,
    Sort,
}

#[derive(Default)]
pub(super) struct SpeakerListState {
    pub(super) panel: Option<BrowsePanel>,
    pub(super) query: String,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) search: SpeakerSearch,
    pub(super) range_index: usize,
    /// Current gallery page, 1-based (0 is treated as 1).
    pub(super) page: usize,
    /// Product pictures for the Browse gallery (unused by other lists).
    pub(super) pictures: ProductPictures,
}

/// Speakers per gallery page, matching the website home page.
pub(super) const BROWSE_PAGE_SIZE: usize = 21;

/// One product picture in the Browse gallery.
#[derive(Clone)]
pub(super) enum ProductPicture {
    Loading,
    Ready(Arc<Image>),
    Unavailable,
}

/// Bounded picture cache for the Browse gallery: only visible cards
/// load, at most a few at a time (mirrors the graph gallery).
#[derive(Default)]
pub(super) struct ProductPictures {
    visible: Vec<String>,
    pub(super) loaded: Rc<HashMap<String, ProductPicture>>,
    in_flight: usize,
}

/// Which catalogue gallery a picture cache belongs to.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ProductGallery {
    Speakers,
    Headphones,
}

pub(super) struct VisibleProductCards {
    pub(super) app: WeakEntity<SpinoramaApp>,
    pub(super) names: Rc<[String]>,
    pub(super) columns: usize,
    pub(super) target: ProductGallery,
}

impl UniformListDecoration for VisibleProductCards {
    fn compute(
        &self,
        rows: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let start = (rows.start * self.columns).min(self.names.len());
        let end = (rows.end * self.columns).min(self.names.len());
        let names = self.names[start..end].to_vec();
        let app = self.app.clone();
        let target = self.target;
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| {
                app.update_product_visibility(target, names, cx)
            });
        });
        div().size_0().into_any_element()
    }
}

/// Website product picture (`pictures/<Brand Model>.webp`).
pub(super) fn speaker_picture_url(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|ch| {
            if matches!(ch, '|' | ':' | '<' | '>' | '"' | '\\' | '/' | '?' | '*') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    format!(
        "{}pictures/{}.webp",
        crate::catalog::SITE,
        urlencoding::encode(&sanitized)
    )
}

impl SpeakerListState {
    pub(super) fn reset_scroll(&mut self) {
        self.page = 1;
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    pub(super) fn restore(&mut self, params: &crate::links::Params) {
        self.query = crate::links::value(params, "search").to_owned();
        self.search = crate::links::speaker_search(params);
        self.range_index = self
            .search
            .ranges
            .iter()
            .position(|range| range.iter().any(|bound| !bound.trim().is_empty()))
            .unwrap_or_default();
        self.reset_scroll();
    }
}

/// One website speaker-card metric line: dynamic icon + label.
#[derive(Clone, Debug, PartialEq)]
enum CardMetricIcon {
    /// $ / $$ / $$$ / ? by per-each price, as on the website.
    Dollars(&'static str),
    Svg(WebsiteIcon, gpui::Hsla),
}

#[derive(Clone, Debug, PartialEq)]
struct CardMetric {
    icon: CardMetricIcon,
    label: String,
}

#[derive(Clone)]
struct BrowseRow {
    name: String,
    brand: String,
    model: String,
    /// Metric lines mirroring the website speaker card.
    metrics: Vec<CardMetric>,
    details: Option<String>,
}

pub(super) fn matching_speakers<'a>(
    speakers: impl IntoIterator<Item = &'a str>,
    query: &str,
) -> Vec<String> {
    let query = query.to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    speakers
        .into_iter()
        .filter(|speaker| {
            if words.is_empty() {
                return true;
            }
            let name = speaker.to_lowercase();
            words.iter().all(|word| name.contains(word))
        })
        .map(str::to_owned)
        .collect()
}

impl SpinoramaApp {
    fn open_destination(
        &mut self,
        destination: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Destination::External(url) = destination {
            crate::links::open_website(url, cx);
            return;
        }
        if matches!(destination, Destination::Page(page) if page == self.page)
            || matches!(destination, Destination::Equalizer(kind) if self.page == Page::EqLibrary && kind == self.eq.kind)
        {
            return;
        }
        dismiss_text_input(window, cx);
        self.close_analysis_select();
        self.close_comparison_picker();
        self.options_menu_open = None;
        self.display_open = false;
        if self.page == Page::OpenLink {
            self.links.status = None;
        }
        match destination {
            Destination::Page(Page::Help) => self.open_help(cx),
            Destination::Page(page @ (Page::HeadphoneBrowse | Page::HeadphoneRanking)) => {
                self.open_headphones(page, cx)
            }
            Destination::Page(
                page @ (Page::Compare | Page::Similar | Page::Ranking | Page::Statistics),
            ) => self.open_explore(page, cx),
            Destination::Page(page) => {
                self.page = page;
                cx.notify();
            }
            Destination::Pareto => {
                self.analysis.open_pareto();
                self.open_explore(Page::Statistics, cx);
            }
            Destination::Equalizer(kind) => self.open_eq(kind, None, cx),
            Destination::External(_) => {}
        }
    }

    fn navigation_selected(&self, destination: Destination) -> bool {
        let section = match self.page {
            Page::Speaker | Page::SpeakerInfo => self.speaker_back,
            Page::SpeakerFilters(list) => list.page(),
            Page::HeadphoneFilters(list) => list.page(),
            Page::HeadphoneDetail => self.headphones.back,
            page => page,
        };
        let section = if section == Page::RankingMeasurements {
            Page::Ranking
        } else {
            section
        };
        match destination {
            Destination::Page(page) => section == page,
            Destination::Equalizer(kind) => {
                matches!(section, Page::EqLibrary | Page::EqPreset) && self.eq.kind == kind
            }
            Destination::Pareto | Destination::External(_) => false,
        }
    }

    fn navigation_item(
        &self,
        item: NavigationItem,
        variant: ButtonVariant,
        fill: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.navigation_selected(item.destination);
        let mut button = Button::new(item.id, self.tr(item.text))
            .icon_left(item.icon)
            .variant(if active {
                ButtonVariant::Primary
            } else {
                variant
            })
            .selected(active)
            .full_width(fill);
        if !fill && self.content_width < 310.0 {
            button = button.size(ButtonSize::Sm);
        }
        Self::plot_control_action(
            item.id,
            button,
            self.tr(item.text),
            cx,
            move |app, window, cx| app.open_destination(item.destination, window, cx),
        )
        .aria_selected(active)
    }

    fn sidebar_item(&self, item: NavigationItem, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let active = self.navigation_selected(item.destination);
        let activate = Rc::new(cx.listener(move |app, _: &(), window, cx| {
            app.open_destination(item.destination, window, cx);
        }));
        let click = activate.clone();
        let accessible = activate.clone();
        div()
            .id(item.id)
            .debug_selector(move || item.id.into())
            .role(Role::Button)
            .aria_label(self.tr(item.text))
            .aria_selected(active)
            .tab_index(0)
            .flex()
            .items_center()
            .min_h(px(36.0))
            .px_2()
            .text_sm()
            .rounded_md()
            .border_1()
            .border_color(theme.surface)
            .cursor_pointer()
            .hover(|el| el.bg(theme.surface_hover))
            .focus(|el| el.border_color(theme.focus_ring))
            .when(active, |el| {
                el.bg(theme.accent_muted).font_weight(FontWeight::SEMIBOLD)
            })
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                accessible(&(), window, cx)
            })
            .on_key_down(move |event, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                    activate(&(), window, cx);
                    cx.stop_propagation();
                }
            })
            .gap_2()
            .child(div().w(px(20.0)).flex_none().text_center().child(item.icon))
            .child(self.tr(item.text))
    }

    fn render_local_measurements_section(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let imports = self.local_state.values().imported_measurements.clone();
        let status = self.import_status.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_secondary)
                            .child("Local measurements"),
                    )
                    .child(
                        Button::new("import-measurement", "Import measurement…").on_click_event(
                            cx.listener(|app, _, _, cx| {
                                app.import_measurement(cx);
                            }),
                        ),
                    ),
            )
            .when_some(status, |el, status| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(status),
                )
            })
            .children(imports.into_iter().enumerate().map(|(index, entry)| {
                let label: gpui::SharedString = entry.name.clone().into();
                div()
                    .id(("local-measurement", index))
                    .debug_selector(move || format!("local-measurement-{index}"))
                    .role(Role::Button)
                    .aria_label(format!("Open {}", entry.name))
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(|el| el.bg(theme.surface_hover))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.open_local_measurement(index, cx);
                    }))
                    .child(label)
            }))
    }

    pub(super) fn render_explore_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let design = cx.design();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("explore-menu")
                    .overflow_y_scroll()
                    .p(px(design.spacing.card_padding))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(
                        [
                            SIMILAR,
                            RANKING,
                            STATISTICS,
                            PARETO,
                            ROOM_FIT,
                            SPEAKER_EQ,
                            HEADPHONES,
                            HEADPHONE_RANKING,
                            HEADPHONE_EQ,
                            HELP,
                        ]
                        .map(|item| self.navigation_item(item, ButtonVariant::Secondary, true, cx)),
                    )
                    .child(self.render_local_measurements_section(cx))
                    .child(self.render_collection_section(cx)),
            )
    }

    pub(super) fn render_window_frame(
        &mut self,
        body: impl IntoElement,
        insets: Edges<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        div()
            .id("app-frame")
            .size_full()
            .flex()
            .relative()
            .bg(theme.background)
            .text_color(theme.text_primary)
            .pt(insets.top)
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right)
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let chord = keystroke.modifiers.platform || keystroke.modifiers.control;
                if chord && keystroke.key == "k" {
                    cx.stop_propagation();
                    app.toggle_command_palette(window, cx);
                } else if app.palette_open {
                    match keystroke.key.as_str() {
                        "backspace" => {
                            cx.stop_propagation();
                            app.palette_backspace();
                            cx.notify();
                        }
                        "space" => {
                            cx.stop_propagation();
                            app.palette_type(" ");
                            cx.notify();
                        }
                        key if key.chars().count() == 1
                            && !keystroke.modifiers.platform
                            && !keystroke.modifiers.control
                            && !keystroke.modifiers.alt =>
                        {
                            cx.stop_propagation();
                            let text = if keystroke.modifiers.shift {
                                key.to_uppercase()
                            } else {
                                key.to_owned()
                            };
                            app.palette_type(&text);
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }))
            .when(self.sidebar_visible, |el| el.child(self.render_sidebar(cx)))
            .child(div().flex_1().min_w_0().min_h_0().child(body))
            .when(self.palette_open, |el| {
                el.child(self.render_command_palette(cx))
            })
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let group = |label, items: &[NavigationItem], cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .px_2()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child(label),
                )
                .children(items.iter().map(|&item| self.sidebar_item(item, cx)))
        };
        let section = |content: Div| {
            div()
                .border_t_1()
                .border_color(theme.border)
                .pt_3()
                .child(content)
        };
        div()
            .id("desktop-sidebar")
            .debug_selector(|| "desktop-sidebar".into())
            .role(Role::Navigation)
            .aria_label("Spinorama navigation")
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .p_2()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .px_2()
                    .py_2()
                    .font_weight(FontWeight::BOLD)
                    .child("Spinorama"),
            )
            .child(group(
                self.tr(crate::strings::Text::Speakers),
                &[
                    BROWSE, COMPARE, SIMILAR, RANKING, STATISTICS, PARETO, SPEAKER_EQ, ROOM_FIT,
                ],
                cx,
            ))
            .child(section(group(
                self.tr(crate::strings::Text::Headphones),
                &[HEADPHONES, HEADPHONE_RANKING, HEADPHONE_EQ],
                cx,
            )))
            .child(section(group(
                self.tr(crate::strings::Text::Customisation),
                &[SETTINGS, HELP, WEBSITE, CODE, BUGS],
                cx,
            )))
    }

    fn open_speaker(&mut self, name: String, cx: &mut Context<Self>) {
        if self
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.default_measurement(&name).is_some())
        {
            self.open_catalog_speaker(&name, cx);
            return;
        }
        self.page = Page::Speaker;
        self.speaker_back = Page::Browse;
        if self.selected_speaker.as_ref() != Some(&name)
            || matches!(
                self.versions_load_state,
                LoadState::Idle | LoadState::Error(_)
            )
        {
            self.select_speaker(name, cx);
        }
        cx.notify();
    }

    pub(super) fn browse_matches(&self, query: &str) -> Vec<String> {
        if let Some(catalog) = &self.catalog {
            matching_speakers(catalog.names(), query)
        } else {
            matching_speakers(self.speakers.iter().map(String::as_str), query)
        }
    }

    fn browse_rows(&self, query: &str) -> Result<Vec<BrowseRow>, String> {
        use crate::catalog::Metric;
        if let Some(catalog) = &self.catalog {
            return Ok(self
                .browse
                .search
                .search(catalog, query)?
                .into_iter()
                .map(|row| {
                    // Metric lines mirroring the website speaker card
                    // (`speaker_card.html`), icons included: price
                    // band as dollars, volume icons whose level and
                    // family follow the scaled metric values.
                    use super::icons::{
                        danger_color, info_color, scaled_flatness, scaled_lfx_hz,
                        scaled_pref_score, success_color, volume_level,
                    };
                    let price = row.value(Metric::Price);
                    let dollars = match price {
                        None => "?",
                        Some(value) if value <= 200.0 => "$",
                        Some(value) if value <= 500.0 => "$$",
                        Some(_) => "$$$",
                    };
                    let raw_score = row.value(Metric::Score);
                    let score = if row.score_is_meaningful() {
                        raw_score
                    } else {
                        None
                    };
                    let lfx = row.value(Metric::Lfx);
                    let flatness = row.value(Metric::Flatness).unwrap_or(0.0);
                    let metrics = vec![
                        CardMetric {
                            icon: CardMetricIcon::Dollars(dollars),
                            label: price.map_or_else(
                                || "Price: ?".into(),
                                |price| format!("Price: {price:.0}"),
                            ),
                        },
                        CardMetric {
                            icon: CardMetricIcon::Svg(
                                WebsiteIcon::VolumeDanger(volume_level(
                                    raw_score.map(scaled_pref_score),
                                )),
                                danger_color(),
                            ),
                            label: format!(
                                "Tonality: {}",
                                score.map_or_else(|| "***".into(), |score| format!("{score:.1}"))
                            ),
                        },
                        CardMetric {
                            icon: CardMetricIcon::Svg(
                                WebsiteIcon::VolumeInfo(volume_level(lfx.map(scaled_lfx_hz))),
                                info_color(),
                            ),
                            label: format!(
                                "Bass extension: {} Hz",
                                lfx.map_or_else(|| "***".into(), |lfx| format!("{lfx:.0}"))
                            ),
                        },
                        CardMetric {
                            icon: CardMetricIcon::Svg(
                                WebsiteIcon::VolumeSuccess(volume_level(Some(scaled_flatness(
                                    flatness,
                                )))),
                                success_color(),
                            ),
                            label: format!("Flatness: ±{flatness:.1} dB"),
                        },
                        CardMetric {
                            icon: CardMetricIcon::Svg(WebsiteIcon::Circle, success_color()),
                            label: if row.power == "active" {
                                "Active".into()
                            } else {
                                row.card_sensitivity().map_or_else(
                                    || "Sensitivity: ? dB".into(),
                                    |value| format!("Sensitivity: {value:.0} dB"),
                                )
                            },
                        },
                        CardMetric {
                            icon: CardMetricIcon::Svg(WebsiteIcon::CircleDot, success_color()),
                            label: row.spl_label().unwrap_or_else(|| "SPL ? dB".into()),
                        },
                    ];
                    let mut detail = Vec::new();
                    if !row.shape.is_empty() {
                        detail.push(crate::speaker_search::category_label(row.shape).to_owned());
                    }
                    if let Some(price) = row.value(Metric::Price) {
                        detail.push(format!("${price:.0} each"));
                    }
                    if let Some(score) = score {
                        detail.push(format!("Score {score:.1}"));
                    }
                    BrowseRow {
                        name: row.name.to_owned(),
                        brand: row.brand.to_owned(),
                        model: row.model().unwrap_or_default().to_owned(),
                        metrics,
                        details: (!detail.is_empty()).then(|| detail.join(" · ")),
                    }
                })
                .collect());
        }
        Ok(self
            .browse_matches(query)
            .into_iter()
            .map(|name| {
                let (brand, model) = match name.split_once(' ') {
                    Some((brand, model)) => (brand.to_owned(), model.to_owned()),
                    None => (name.clone(), String::new()),
                };
                BrowseRow {
                    name,
                    brand,
                    model,
                    metrics: Vec::new(),
                    details: None,
                }
            })
            .collect())
    }

    pub(super) fn product_pictures(&mut self, target: ProductGallery) -> &mut ProductPictures {
        match target {
            ProductGallery::Speakers => &mut self.browse.pictures,
            ProductGallery::Headphones => &mut self.headphones.browse.pictures,
        }
    }

    fn product_gallery_active(&self, target: ProductGallery) -> bool {
        match target {
            ProductGallery::Speakers => self.page == Page::Browse,
            ProductGallery::Headphones => self.page == Page::HeadphoneBrowse,
        }
    }

    pub(super) fn update_product_visibility(
        &mut self,
        target: ProductGallery,
        names: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if !self.product_gallery_active(target) || self.product_pictures(target).visible == names {
            return;
        }
        self.product_pictures(target).visible = names;
        let visible = self.product_pictures(target).visible.clone();
        Rc::make_mut(&mut self.product_pictures(target).loaded).retain(|name, picture| {
            matches!(picture, ProductPicture::Loading) || visible.contains(name)
        });
        self.load_visible_product_pictures(target, cx);
    }

    pub(super) fn load_visible_product_pictures(
        &mut self,
        target: ProductGallery,
        cx: &mut Context<Self>,
    ) {
        const MAX_IN_FLIGHT: usize = 4;
        while self.product_pictures(target).in_flight < MAX_IN_FLIGHT {
            let cache = self.product_pictures(target);
            let Some(name) = cache
                .visible
                .iter()
                .find(|name| !cache.loaded.contains_key(*name))
                .cloned()
            else {
                break;
            };
            Rc::make_mut(&mut self.product_pictures(target).loaded)
                .insert(name.clone(), ProductPicture::Loading);
            self.product_pictures(target).in_flight += 1;
            let assets = self.public_assets();
            let url = speaker_picture_url(&name);
            let task = self.data_task(
                async move { assets.picture(url).await.map(|picture| picture.value) },
                cx,
            );
            cx.spawn(async move |app: WeakEntity<Self>, cx| {
                let picture = match task.await {
                    Ok(image) => ProductPicture::Ready(image),
                    Err(_) => ProductPicture::Unavailable,
                };
                let _ = app.update(cx, |app, cx| {
                    app.product_pictures(target).in_flight -= 1;
                    let visible = app.product_pictures(target).visible.contains(&name);
                    let store = Rc::make_mut(&mut app.product_pictures(target).loaded);
                    if visible {
                        store.insert(name, picture);
                        cx.notify();
                    } else {
                        store.remove(&name);
                    }
                    if app.product_gallery_active(target) {
                        app.load_visible_product_pictures(target, cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Website-style Browse header: search box plus icon-only
    /// Filter (sliders) and Sort buttons opening the panels.
    fn browse_header(
        &mut self,
        filter_count: usize,
        have_catalog: bool,
        panel: Option<BrowsePanel>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let search_app = cx.entity().downgrade();
        let submit_app = search_app.clone();
        let filter_app = cx.entity().downgrade();
        let sort_app = cx.entity().downgrade();
        let filter_label = if filter_count == 0 {
            "Filter".to_owned()
        } else {
            format!("Filter ({filter_count} active)")
        };
        div()
            .id("browse-header")
            .debug_selector(|| "browse-header".into())
            .h(px(40.0))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(with_software_keyboard_search(
                        SearchBar::new("browse-search")
                            .value(self.browse.query.clone())
                            .aria_label(self.tr(crate::strings::Text::SearchSpeakers))
                            .placeholder(self.tr(crate::strings::Text::SearchByBrandOrModel))
                            .custom_icon(
                                WebsiteIcon::Search
                                    .element(px(16.0))
                                    .text_color(theme.text_muted),
                            )
                            .on_change(move |value, _, cx| {
                                let _ = search_app.update(cx, |app, cx| {
                                    app.browse.query = value.to_owned();
                                    app.browse.reset_scroll();
                                    cx.notify();
                                });
                            })
                            .on_submit(move |value, _, cx| {
                                let _ = submit_app.update(cx, |app, cx| {
                                    if let Ok(matches) = app.browse_rows(value)
                                        && let [speaker] = matches.as_slice()
                                    {
                                        app.open_speaker(speaker.name.clone(), cx);
                                    }
                                });
                            }),
                    )),
            )
            .when(have_catalog, |el| {
                el.child(
                    div()
                        .id("browse-filters-area")
                        .debug_selector(|| "browse-filters".into())
                        .child(
                            IconButton::with_child(
                                "browse-filter-menu",
                                WebsiteIcon::Sliders
                                    .element(px(18.0))
                                    .text_color(theme.text_primary),
                            )
                            .aria_label(filter_label)
                            .selected(panel == Some(BrowsePanel::Filters) || filter_count > 0)
                            .on_click(move |_window, cx| {
                                let _ = filter_app.update(cx, |app, cx| {
                                    app.close_analysis_select();
                                    app.browse.panel = (app.browse.panel
                                        != Some(BrowsePanel::Filters))
                                    .then_some(BrowsePanel::Filters);
                                    cx.notify();
                                });
                            }),
                        ),
                )
                .child(
                    div()
                        .id("browse-sort-area")
                        .debug_selector(|| "browse-sort-menu".into())
                        .child(
                            IconButton::with_child(
                                "browse-sort-menu",
                                WebsiteIcon::Sort
                                    .element(px(18.0))
                                    .text_color(theme.text_primary),
                            )
                            .aria_label("Sort")
                            .selected(panel == Some(BrowsePanel::Sort))
                            .on_click(move |_window, cx| {
                                let _ = sort_app.update(cx, |app, cx| {
                                    app.close_analysis_select();
                                    app.browse.panel = (app.browse.panel
                                        != Some(BrowsePanel::Sort))
                                    .then_some(BrowsePanel::Sort);
                                    cx.notify();
                                });
                            }),
                        ),
                )
            })
    }

    pub(super) fn render_browse(&mut self, _window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let (rows, filter_error) = match self.browse_rows(&self.browse.query) {
            Ok(rows) => (rows, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let count = rows.len();
        let have_catalog = self.catalog.is_some();
        let filter_count = self.browse.search.active_filters();
        let state = if self.catalog_load == LoadState::Idle
            || (self.catalog.is_none() && self.speakers_load_state == LoadState::Loaded)
        {
            &self.speakers_load_state
        } else {
            &self.catalog_load
        };
        let status = filter_error.unwrap_or_else(|| match state {
            LoadState::Idle => "Speaker catalog is unavailable.".into(),
            LoadState::Loading => "Loading speakers…".into(),
            LoadState::Error(error) => format!("Could not load speakers. {error}"),
            LoadState::Loaded if rows.is_empty() => "No speakers match your search.".into(),
            LoadState::Loaded if count == 1 => "1 speaker".into(),
            LoadState::Loaded => format!("{count} speakers"),
        });
        let loading = *state == LoadState::Loading;
        let retry = self.online_requests
            && !self.catalog_refreshing
            && matches!(state, LoadState::Error(_));

        #[cfg(any(target_os = "android", target_os = "ios"))]
        self.report_browse_startup_frame(_window, count);

        // Website-style header menus: pop-down card on wide
        // screens, full-width panel under the header on narrow ones.
        let panel = self.browse.panel;
        let wide = self.content_width >= 900.0;
        let mut overlay_panel = None;
        let mut inline_panel = None;
        if have_catalog && let Some(panel) = panel {
            if wide {
                overlay_panel = Some(self.browse_panel_card(
                    panel,
                    count,
                    Some((self.content_height - 140.0).max(240.0)),
                    cx,
                ));
            } else {
                inline_panel = Some(self.browse_panel_card(panel, count, None, cx));
            }
        }
        let backdrop_app = cx.entity().downgrade();
        let overlay_bg = theme.overlay_bg;

        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!self.sidebar_visible, |el| {
                el.child(self.render_navigation(cx))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p(px(design.spacing.card_padding))
                    .gap(px(design.spacing.control_gap))
                    // Like the website home page: one header row
                    // with search, filter and sort menus, then the
                    // speaker gallery (no banner/title block).
                    .child(self.browse_header(filter_count, have_catalog, panel, cx))
                    .children(inline_panel)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(design.spacing.control_gap))
                            .text_color(theme.text_secondary)
                            .when(loading, |el| el.child(Spinner::new().size(SpinnerSize::Sm)))
                            .child(status)
                            .when(retry, |el| {
                                el.child(Self::catalog_refresh_button("browse-retry", "Retry", cx))
                            }),
                    )
                    .when(have_catalog, |el| {
                        el.children(self.catalog_notice(
                            self.catalog_freshness,
                            "speaker catalog",
                            cx,
                        ))
                    })
                    .when(count > 0, |el| {
                        // Card gallery like the website home page:
                        // product picture, brand/model, then the web
                        // card metrics. Uniform rows of fitted columns
                        // keep 1000+ speakers virtualised.
                        let app = cx.entity().downgrade();
                        let selected = self.selected_speaker.clone();
                        let gap = design.spacing.control_gap;
                        let available =
                            (self.content_width - 2.0 * design.spacing.card_padding).max(160.0);
                        let min_card = if self.sidebar_visible { 208.0 } else { 164.0 };
                        let columns =
                            (((available + gap) / (min_card + gap)).floor() as usize).clamp(1, 6);
                        let card_w = (available - gap * (columns - 1) as f32) / columns as f32;
                        let picture_h = (card_w * 1.5).min(400.0);
                        // Brand + model + six metric rows must fit:
                        // padding 16 + 2x24 name lines + 6x20 metrics
                        // + 7x4 gaps = 212.
                        const CARD_TEXT_H: f32 = 212.0;
                        let row_h = picture_h + CARD_TEXT_H + gap;
                        // Paginated like the website: 21 speakers per page.
                        let total_pages = count.div_ceil(BROWSE_PAGE_SIZE).max(1);
                        let page = self.browse.page.clamp(1, total_pages);
                        let index_offset = (page - 1) * BROWSE_PAGE_SIZE;
                        let page_end = (index_offset + BROWSE_PAGE_SIZE).min(count);
                        let rows: Rc<[BrowseRow]> = rows[index_offset..page_end].to_vec().into();
                        let grid_rows = rows.len().div_ceil(columns);
                        let names: Rc<[String]> =
                            rows.iter().map(|row| row.name.clone()).collect();
                        let pictures = self.browse.pictures.loaded.clone();
                        let visible = VisibleProductCards {
                            app: app.clone(),
                            names,
                            columns,
                            target: ProductGallery::Speakers,
                        };
                        el.child(
                            uniform_list("browse-results", grid_rows, move |range, _, _app_context| {
                                range
                                    .map(|grid_row| {
                                        let first = grid_row * columns;
                                        div()
                                            .h(px(row_h))
                                            .flex()
                                            .gap(px(gap))
                                            .pb(px(gap))
                                            .children((first..(first + columns).min(rows.len())).map(
                                                |index| {
                                                    let row = &rows[index];
                                                    let index = index + index_offset;
                                                    let name = row.name.clone();
                                                    let selected = selected.as_ref() == Some(&name);
                                                    let app = app.clone();
                                                    let label = row.details.as_ref().map_or_else(
                                                        || name.clone(),
                                                        |details| format!("{name}. {details}"),
                                                    );
                                                    let select_name = name.clone();
                                                    let select = move |cx: &mut App| {
                                                        let _ = app.update(cx, |app, cx| {
                                                            app.open_speaker(select_name.clone(), cx)
                                                        });
                                                    };
                                                    let click = select.clone();
                                                    let accessible = select.clone();
                                                    let picture = pictures.get(&name);
                                                    let card = div()
                                                        .id(ElementId::NamedInteger(
                                                            "browse-speaker".into(),
                                                            index as u64,
                                                        ))
                                                        .debug_selector(move || {
                                                            format!("browse-speaker-{index}")
                                                        })
                                                        .role(Role::Button)
                                                        .aria_label(label)
                                                        .aria_selected(selected)
                                                        .tab_index(0)
                                                        .w(px(card_w))
                                                        .flex_none()
                                                        .flex()
                                                        .flex_col()
                                                        .overflow_hidden()
                                                        .rounded_md()
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .bg(theme.surface)
                                                        .when(selected, |el| el.bg(theme.accent_muted))
                                                        .cursor_pointer()
                                                        .hover(|el| el.bg(theme.surface_hover))
                                                        .focus(|el| {
                                                            el.border_1().border_color(theme.focus_ring)
                                                        })
                                                        .on_click(move |_, _, cx| click(cx))
                                                        .on_a11y_action(
                                                            AccessibleAction::Click,
                                                            move |_, _, cx| accessible(cx),
                                                        )
                                                        .on_key_down(move |event, _, cx| {
                                                            if matches!(
                                                                event.keystroke.key.as_str(),
                                                                "enter" | "space" | " "
                                                            ) {
                                                                select(cx);
                                                                cx.stop_propagation();
                                                            }
                                                        })
                                                        .child(
                                                            div()
                                                                .w_full()
                                                                .h(px(picture_h))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .bg(theme.surface_hover)
                                                                .text_color(theme.text_secondary)
                                                                .when(
                                                                    matches!(picture, Some(ProductPicture::Loading)),
                                                                    |el| {
                                                                        el.child(
                                                                            Spinner::new().size(SpinnerSize::Sm),
                                                                        )
                                                                    },
                                                                )
                                                                .when(
                                                                    !matches!(
                                                                        picture,
                                                                        Some(ProductPicture::Ready(_))
                                                                            | Some(ProductPicture::Loading)
                                                                    ),
                                                                    |el| el.child(row.brand.clone()),
                                                                )
                                                                .when_some(
                                                                    match picture {
                                                                        Some(ProductPicture::Ready(image)) => {
                                                                            Some(image.clone())
                                                                        }
                                                                        _ => None,
                                                                    },
                                                                    |el, image| {
                                                                        el.child(
                                                                            img(image)
                                                                                .size_full()
                                                                                .object_fit(ObjectFit::Cover),
                                                                        )
                                                                    },
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap_1()
                                                                .p_2()
                                                                .child(
                                                                    div()
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .truncate()
                                                                        .child(row.brand.clone()),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .truncate()
                                                                        .text_color(theme.text_secondary)
                                                                        .child(row.model.clone()),
                                                                )
                                                                .children(row.metrics.iter().enumerate().map(|(metric_index, line)| {
                                                                    div()
                                                                        .id(ElementId::NamedInteger(
                                                                            "browse-metric".into(),
                                                                            (index * 10 + metric_index) as u64,
                                                                        ))
                                                                        .debug_selector(move || {
                                                                            format!("browse-metric-{index}-{metric_index}")
                                                                        })
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_1()
                                                                        .child(
                                                                            div()
                                                                                .w(px(22.0))
                                                                                .flex_none()
                                                                                .flex()
                                                                                .justify_center()
                                                                                .child(match &line.icon {
                                                                                    CardMetricIcon::Dollars(signs) => div()
                                                                                        .text_sm()
                                                                                        .font_weight(FontWeight::BOLD)
                                                                                        .child(*signs)
                                                                                        .into_any_element(),
                                                                                    CardMetricIcon::Svg(icon, color) => icon
                                                                                        .element(px(18.0))
                                                                                        .text_color(*color)
                                                                                        .into_any_element(),
                                                                                }),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_sm()
                                                                                .truncate()
                                                                                .child(line.label.clone()),
                                                                        )
                                                                })),
                                                        );
                                                    #[cfg(all(
                                                        target_os = "macos",
                                                        feature = "capture-bench"
                                                    ))]
                                                    let card = card.relative().when(index == 0, |el| {
                                                        el.children(crate::ui_bench::anchor(
                                                            crate::ui_bench::Workload::Browse,
                                                            _app_context,
                                                        ))
                                                    });
                                                    card
                                                },
                                            ))
                                    })
                                    .collect()
                            })
                            .track_scroll(&self.browse.scroll)
                            .with_decoration(visible)
                            .flex_1()
                            .min_h_0(),
                        )
                        .when(total_pages > 1, |el| {
                            let app = cx.entity().clone();
                            el.child(
                                div()
                                    .id("browse-pagination-area")
                                    .debug_selector(|| "browse-pagination".into())
                                    .flex()
                                    .justify_center()
                                    .child(
                                        Pagination::new("browse-pagination")
                                            .page(page)
                                            .total_pages(total_pages)
                                            .siblings(1)
                                            .size(gpui_ui_kit::PaginationSize::Sm)
                                            .aria_label("Speaker pages")
                                            .on_change(move |next, _, cx| {
                                                app.update(cx, |app, cx| {
                                                    app.browse.page = next;
                                                    app.browse
                                                        .scroll
                                                        .scroll_to_item_strict(0, ScrollStrategy::Top);
                                                    cx.notify();
                                                });
                                            }),
                                    ),
                            )
                        })
                    })
                    .when(overlay_panel.is_some(), |el| {
                        el.child(
                            div()
                                .id("browse-panel-backdrop")
                                .debug_selector(|| "browse-panel-backdrop".into())
                                .absolute()
                                .inset_0()
                                .bg(overlay_bg)
                                .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_up(
                                    MouseButton::Left,
                                    move |_event, _window, cx| {
                                        cx.stop_propagation();
                                        let _ = backdrop_app.update(cx, |app, cx| {
                                            app.browse.panel = None;
                                            cx.notify();
                                        });
                                    },
                                ),
                        )
                    })
                    .children(overlay_panel.map(|card| {
                        div()
                            .absolute()
                            .top(px(
                                design.spacing.card_padding
                                    + 40.0
                                    + design.spacing.control_gap,
                            ))
                            .right(px(design.spacing.card_padding))
                            .w(px(600.0))
                            .child(card)
                    })),
            )
    }

    pub(super) fn compact_statistics_toolbar(&self) -> bool {
        self.page == Page::Statistics
            && self.content_width < 400.0
            && self.analysis.display_chart().is_some()
    }

    fn parent_navigation(&self, page: Page) -> (&'static str, Page) {
        let named = |target| {
            let label = match target {
                Page::Browse => self.tr(crate::strings::Text::Browse),
                Page::Compare => "Compare",
                Page::Explore => "Explore",
                Page::HeadphoneBrowse => "Headphones",
                Page::HeadphoneDetail | Page::Speaker => "Details",
                Page::HeadphoneRanking | Page::Ranking => "Ranking",
                Page::RankingMeasurements => "Measurements",
                Page::Settings => "Settings",
                Page::Similar => "Similar",
                Page::SpeakerInfo => "Data & EQ",
                Page::Statistics => "Statistics",
                _ => "Back",
            };
            (label, target)
        };
        match page {
            Page::Speaker if self.gallery_return => ("Gallery", Page::GraphGallery),
            Page::GraphGallery => ("Details", Page::Speaker),
            Page::SpeakerInfo => ("Speaker", Page::Speaker),
            Page::SpeakerFilters(list) => match list {
                SpeakerList::Browse => (self.tr(crate::strings::Text::Browse), Page::Browse),
                SpeakerList::Ranking => ("Ranking", Page::Ranking),
                SpeakerList::Equalizer => ("Presets", Page::EqLibrary),
            },
            Page::RankingMeasurements => ("Ranking", Page::Ranking),
            Page::Ranking
            | Page::Statistics
            | Page::EqLibrary
            | Page::HeadphoneBrowse
            | Page::HeadphoneRanking => ("Explore", Page::Explore),
            Page::EqPreset => match self.eq.back {
                Some(target @ (Page::Speaker | Page::SpeakerInfo | Page::HeadphoneDetail)) => {
                    named(target)
                }
                _ => ("Presets", Page::EqLibrary),
            },
            Page::HeadphoneDetail => named(self.headphones.back),
            Page::LocalMeasurement => ("Explore", Page::Explore),
            Page::RoomFit => ("Explore", Page::Explore),
            Page::HeadphoneFilters(list) => match list {
                HeadphoneList::Browse => ("Headphones", Page::HeadphoneBrowse),
                HeadphoneList::Ranking => ("Ranking", Page::HeadphoneRanking),
                HeadphoneList::Equalizer => ("Presets", Page::EqLibrary),
            },
            Page::Help => ("Back", self.links.help_back),
            Page::OpenLink => ("Back", self.links.back),
            Page::Speaker => named(self.speaker_back),
            Page::Compare => named(self.compare.back()),
            Page::Similar => named(self.similar.back),
            Page::Browse | Page::Explore | Page::Settings => {
                (self.tr(crate::strings::Text::Browse), Page::Browse)
            }
        }
    }

    pub(super) fn measurement_link_return(&self, origin: Page, detail: Page) -> Page {
        let mut target = if origin == Page::Help {
            self.links.help_back
        } else {
            origin
        };
        let mut page = target;
        let mut visited = Vec::new();
        while page != Page::Browse {
            if visited.contains(&page) {
                return Page::Browse;
            }
            visited.push(page);
            let (_, parent) = self.parent_navigation(page);
            let measurement_detail = match page {
                Page::Speaker | Page::SpeakerInfo | Page::GraphGallery => Some(Page::Speaker),
                Page::HeadphoneDetail => Some(Page::HeadphoneDetail),
                _ => None,
            };
            // These pages share the selection replaced by the link.
            if measurement_detail == Some(detail) {
                target = parent;
            }
            page = parent;
        }
        target
    }

    fn back_destination(&self) -> Option<(&'static str, Page)> {
        Some(match self.page {
            Page::Browse => return None,
            Page::Speaker if self.contour_values_open() => ("Plot", Page::Speaker),
            Page::Compare if self.compare.saved_panel => ("Chart", Page::Compare),
            Page::Compare if self.compare.expanded => ("Compare", Page::Compare),
            Page::Statistics if self.analysis.statistics_members_open() => {
                ("Results", Page::Statistics)
            }
            Page::Statistics if self.analysis.statistics_results_open() => {
                ("Chart", Page::Statistics)
            }
            Page::Statistics if self.analysis.statistics_expanded => {
                ("Statistics", Page::Statistics)
            }
            page => self.parent_navigation(page),
        })
    }

    fn navigate_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, target)) = self.back_destination() else {
            return;
        };
        dismiss_text_input(window, cx);
        self.close_analysis_select();
        self.close_comparison_picker();
        match self.page {
            Page::Compare if self.compare.saved_panel => {
                self.compare.saved_panel = false;
                self.compare.saved.name = None;
            }
            Page::Compare if self.compare.expanded => self.set_comparison_expanded(false),
            Page::Statistics if self.analysis.statistics_members_open() => {
                self.analysis.close_statistics_members();
            }
            Page::Statistics if self.analysis.statistics_results_open() => {
                self.analysis.close_statistics_results();
            }
            Page::Statistics if self.analysis.statistics_expanded => {
                self.analysis.close_statistics_view();
            }
            Page::OpenLink => self.links.status = None,
            Page::Speaker if self.contour_values_open() => self.close_contour_values(),
            Page::Speaker => {
                self.gallery_return = false;
                self.frequency_inspection.reset();
            }
            _ => {}
        }
        self.page = target;
        self.close_display_panel();
        self.graph_dropdown_open = false;
    }

    /// Reports whether Android Back can close a view in this window.
    #[cfg(target_os = "android")]
    pub fn handles_system_back(&self) -> bool {
        self.picture_viewer.is_some() || self.back_destination().is_some()
    }

    /// Closes a view in response to Android Back.
    #[cfg(any(test, target_os = "android"))]
    pub fn system_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picture_viewer.is_some() {
            self.close_picture_viewer(window, cx);
            return;
        }
        self.navigate_back(window, cx);
        cx.notify();
    }

    pub(super) fn render_navigation(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let compact_browse = self.page == Page::Browse && self.content_width < 400.0;
        let compact_statistics = self.compact_statistics_toolbar();
        let frequency_plot = self.supports_frequency_inspection();
        let compact_plot_toolbar = frequency_plot && super::use_phone_display(self.content_width);
        let title = match self.page {
            Page::Browse => "Spinorama".into(),
            Page::SpeakerFilters(SpeakerList::Browse) => "Speaker filters".into(),
            Page::SpeakerFilters(SpeakerList::Ranking) => "Ranking filters".into(),
            Page::SpeakerFilters(SpeakerList::Equalizer) => "Speaker EQ filters".into(),
            Page::SpeakerInfo => "Data & EQ".into(),
            Page::GraphGallery => "Graph gallery".into(),
            Page::LocalMeasurement => "Local measurement".into(),
            Page::RoomFit => "Room fit".into(),
            Page::Compare if self.compare.saved_panel => "Saved comparisons".into(),
            Page::Compare if self.compare.expanded => self.compare.graph.into(),
            Page::Compare => "Compare".into(),
            Page::Similar => "Similar speakers".into(),
            Page::Explore => "Explore".into(),
            Page::Ranking => "Speaker ranking".into(),
            Page::RankingMeasurements => self.analysis.ranking_measurements_title(),
            Page::Statistics if self.analysis.statistics_expanded => {
                self.analysis.statistics_view_title().into()
            }
            Page::Statistics => "Statistics".into(),
            Page::EqLibrary | Page::EqPreset => self.eq.kind.title().into(),
            Page::HeadphoneBrowse => "Headphones".into(),
            Page::HeadphoneRanking => "Headphone ranking".into(),
            Page::HeadphoneFilters(HeadphoneList::Equalizer) => "Headphone EQ filters".into(),
            Page::HeadphoneFilters(_) => "Headphone filters".into(),
            Page::HeadphoneDetail => "Headphone details".into(),
            Page::Settings => "Settings".into(),
            Page::Help => "Help".into(),
            Page::OpenLink => "Open link".into(),
            Page::Speaker => self.selected_speaker.clone().unwrap_or_default(),
        };

        div()
            .h(px(TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(design.spacing.card_padding))
            .gap(px(if compact_plot_toolbar {
                design.spacing.control_gap * 0.5
            } else {
                design.spacing.control_gap
            }))
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .when(compact_browse, |el| el.justify_between())
            .when_some(self.back_destination(), |el, (label, _)| {
                let back = if compact_statistics {
                    Button::new("navigation-back", "Back").size(ButtonSize::Sm)
                } else if compact_plot_toolbar {
                    Button::new("navigation-back", label).size(ButtonSize::Sm)
                } else {
                    Button::new("navigation-back", label)
                };
                el.child(Self::plot_control_action(
                    "navigation-back",
                    back,
                    label,
                    cx,
                    Self::navigate_back,
                ))
            })
            .when(!compact_browse, |el| {
                el.child(
                    div()
                        .id("navigation-title")
                        .when(!title.is_empty(), |el| {
                            el.role(Role::Heading)
                                .aria_level(1)
                                .aria_label(title.clone())
                        })
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text_primary)
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
            })
            .when(
                matches!(self.page, Page::Speaker | Page::SpeakerInfo),
                |el| el.children(self.speaker_link_button(compact_plot_toolbar, cx)),
            )
            .child(Self::plot_control_action(
                "command-palette-open",
                Button::new("command-palette-open", "\u{2318}K").size(ButtonSize::Sm),
                "Command palette",
                cx,
                |app, window, cx| app.toggle_command_palette(window, cx),
            ))
            .children(self.display_panel_button(cx))
            .when(
                self.page == Page::Compare && self.compare.expanded && !self.compare.saved_panel,
                |el| {
                    el.child(Self::plot_control(
                        "compare-saved-panel",
                        Button::new("compare-saved-panel", "Saved")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Secondary),
                        "Saved comparisons",
                        cx,
                        |app| {
                            app.close_display_panel();
                            app.compare.saved_panel = true;
                            app.compare.saved.open = true;
                            app.compare.inspection.clear_plot_fields();
                        },
                    ))
                },
            )
            .when(self.has_context_help(), |el| {
                el.child(Self::plot_control_action(
                    "context-help",
                    Button::new("context-help", "?")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Secondary),
                    "Help for this screen",
                    cx,
                    |app, window, cx| {
                        dismiss_text_input(window, cx);
                        app.open_context_help(cx);
                    },
                ))
            })
            .when(self.page == Page::Browse && !self.sidebar_visible, |el| {
                el.children(
                    [COMPARE, EXPLORE, SETTINGS]
                        .map(|item| self.navigation_item(item, ButtonVariant::Primary, false, cx)),
                )
            })
            .when(frequency_plot, |el| {
                let size = if compact_plot_toolbar {
                    ButtonSize::Sm
                } else {
                    ButtonSize::Md
                };
                el.child(Self::plot_control(
                    "zoom-frequency",
                    Button::new("zoom-frequency", "+").size(size),
                    "Zoom in on frequency",
                    cx,
                    |app| app.zoom_frequency(0.5, 2.0),
                ))
                .child(Self::plot_control(
                    "reset-plot-view",
                    Button::new(
                        "reset-plot-view",
                        if compact_plot_toolbar {
                            "Reset"
                        } else {
                            "Reset view"
                        },
                    )
                    .size(size),
                    "Reset plot view",
                    cx,
                    Self::reset_plot_view,
                ))
            })
    }

    pub(super) fn reset_plot_view(&mut self) {
        self.frequency_inspection.reset_view();
        self.contour_inspection.clear_point();
        self.freq_spl_zoom.reset();
        self.spl_contour_zoom.reset();
        self.directivity_contour_zoom.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, SpinoramaApp};
    use crate::api::{extract_cea2034_curves_original, parse_plot};
    use crate::preferences::LocalState;
    use crate::types::{LoadState, PlotSection};
    use gpui::{
        Modifiers, MouseButton, PinchEvent, PointerDevice, PointerEvent, PointerPhase,
        TestAppContext, TouchPhase, VisualTestContext, point, px, size,
    };

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let position = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn speaker_plot_offers_curve_data_export(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let fixture =
            serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                .expect("fixture JSON");
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.current_section = PlotSection::CEA2034;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.cea2034_curves =
                extract_cea2034_curves_original(&fixture, "CEA2034").expect("CEA2034 curves");
            app.cea_plot = Some(parse_plot(&fixture).expect("CEA2034 plot"));
            app.data_load_state = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("export-data-csv").is_some());
        assert!(cx.debug_bounds("export-data-json").is_some());
        window
            .update(&mut cx, |app, _, _| {
                let (title, series) = app.current_curve_series().expect("exportable curves");
                assert!(title.contains("KEF R3"), "{title}");
                assert!(series.iter().any(|curve| curve.name == "On Axis"));
                let csv = crate::data_export::to_csv(&series);
                assert!(csv.starts_with("frequency_hz,"), "{:.40}", csv);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn browse_is_a_card_gallery_with_search_on_top(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            catalog["A Pair"]["measurements"]["alt"]["specifications"] =
                serde_json::json!({"sensitivity": 88.7, "SPL": {"peak": 124}});
            app.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        // Search sits above the gallery, like the website home page.
        let search = cx.debug_bounds("browse-search").unwrap();
        let first = cx.debug_bounds("browse-speaker-0").unwrap();
        let second = cx.debug_bounds("browse-speaker-1").unwrap();
        assert!(search.bottom() <= first.top(), "{search:?} vs {first:?}");
        // Cards form a grid: the second card is right of the first
        // on the same row, and cards are portrait (picture on top).
        assert_eq!(first.top(), second.top());
        assert!(second.left() > first.right(), "{first:?} vs {second:?}");
        assert!(first.size.height > first.size.width, "{first:?}");
        // All six metric rows fit inside the card (sensitivity and
        // SPL used to be clipped below the fixed card height).
        let spl_row = cx
            .debug_bounds("browse-metric-0-5")
            .expect("SPL metric row");
        assert!(
            spl_row.bottom() <= first.bottom(),
            "SPL row {spl_row:?} outside card {first:?}"
        );
        let sensitivity_row = cx
            .debug_bounds("browse-metric-0-4")
            .expect("sensitivity metric row");
        assert!(sensitivity_row.bottom() <= first.bottom());
        // Card metrics mirror the website speaker card.
        window
            .update(&mut cx, |app, _, _| {
                let rows = app.browse_rows("").unwrap();
                let card = rows.iter().find(|row| row.name == "A Pair").unwrap();
                assert_eq!(card.brand, "A");
                let labels: Vec<_> = card
                    .metrics
                    .iter()
                    .map(|line| line.label.as_str())
                    .collect();
                assert!(labels.contains(&"Price: 100"), "{labels:?}");
                assert!(labels.contains(&"Tonality: 4.0"), "{labels:?}");
                assert!(labels.contains(&"Bass extension: 53 Hz"), "{labels:?}");
                // Icons follow the metadata like the website: $100
                // each is one dollar sign; score 4.0 scales to 30
                // (volume level 0); 53 Hz scales to 50 (level 1).
                assert!(matches!(
                    card.metrics[0].icon,
                    super::CardMetricIcon::Dollars("$")
                ));
                assert!(matches!(
                    card.metrics[1].icon,
                    super::CardMetricIcon::Svg(super::WebsiteIcon::VolumeDanger(0), _)
                ));
                assert!(matches!(
                    card.metrics[2].icon,
                    super::CardMetricIcon::Svg(super::WebsiteIcon::VolumeInfo(1), _)
                ));
                // Declared spec sensitivity and peak SPL reach the card.
                assert!(labels.contains(&"Sensitivity: 89 dB"), "{labels:?}");
                assert!(labels.contains(&"Peak SPL: 124 dB"), "{labels:?}");
            })
            .unwrap();
    }

    #[gpui::test]
    async fn browse_gallery_paginates_like_the_website(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let speakers: serde_json::Map<String, serde_json::Value> = (0..25)
            .map(|index| {
                (
                    format!("Brand{index} Model{index}"),
                    serde_json::json!({
                        "brand": format!("Brand{index}"),
                        "model": format!("Model{index}"),
                        "shape": "bookshelves",
                        "type": "passive",
                        "price": "200",
                        "amount": "pair",
                        "default_measurement": "asr",
                        "measurements": {"asr": {"origin": "ASR", "quality": "high"}}
                    }),
                )
            })
            .collect();
        let catalog = serde_json::to_string(&speakers).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(&catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("browse-speaker-0").is_some());
        let pager = cx.debug_bounds("browse-pagination").expect("pagination");
        // Next-page stepper just right of the centred page buttons.
        let next = point(pager.center().x + px(45.0), pager.center().y);
        cx.simulate_mouse_down(next, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(next, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| assert_eq!(app.browse.page, 2))
            .unwrap();
        // Page 2 holds the remaining 4 speakers (global card ids).
        assert!(cx.debug_bounds("browse-speaker-21").is_some());
        assert!(cx.debug_bounds("browse-speaker-0").is_none());
    }

    #[gpui::test]
    async fn desktop_sidebar_links_keep_browse_state_and_hide_for_a_full_screen_chart(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.browse.search.brand = "A".into();
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let sidebar = cx.debug_bounds("desktop-sidebar").unwrap();
        let row = cx.debug_bounds("browse-speaker-0").unwrap();
        assert!(sidebar.right() < row.left());
        assert!(cx.debug_bounds("open-explore").is_none());
        click(&mut cx, "browse-search");
        cx.simulate_input("Pair");
        cx.run_until_parked();
        click(&mut cx, "explore-pareto");
        let chart = cx.debug_bounds("statistics-chart").unwrap();
        assert!(sidebar.right() < chart.left());
        click(&mut cx, "statistics-full-screen");
        assert!(cx.debug_bounds("desktop-sidebar").is_none());
        assert!(cx.debug_bounds("statistics-chart").unwrap().size.width > chart.size.width);
        click(&mut cx, "statistics-full-screen");
        click(&mut cx, "sidebar-browse");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.browse.query, "Pair");
                assert_eq!(app.browse.search.brand, "A");
                assert_eq!(app.page, Page::Browse);
            })
            .unwrap();
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("desktop-sidebar").is_none());
        assert!(cx.debug_bounds("open-explore").is_some());
        assert!(cx.debug_bounds("browse-speaker-0").is_some());
    }

    #[gpui::test]
    async fn sidebar_sections_order_and_external_links(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(1100.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let top = |cx: &mut VisualTestContext, selector: &'static str| {
            cx.debug_bounds(selector).expect(selector).origin.y
        };
        // Speakers, then Headphones, then Customisation with links.
        assert!(top(&mut cx, "sidebar-browse") < top(&mut cx, "explore-headphones"));
        assert!(top(&mut cx, "explore-headphones") < top(&mut cx, "open-settings"));
        assert!(top(&mut cx, "explore-room-fit") < top(&mut cx, "explore-headphones"));
        click(&mut cx, "sidebar-bugs");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://github.com/spinorama-org/spinorama/issues")
        );
        click(&mut cx, "sidebar-code");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://github.com/spinorama-org/spinorama")
        );
        window
            .update(&mut cx, |app, _, _| assert_eq!(app.page, Page::Browse))
            .unwrap();
    }

    #[gpui::test]
    async fn browse_header_panels_pop_down_wide_and_stack_narrow(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(1100.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        // One header row: search, then filter and sort icon buttons.
        let search = cx.debug_bounds("browse-search").expect("search");
        let filters = cx.debug_bounds("browse-filters").expect("filter button");
        let sort = cx.debug_bounds("browse-sort-menu").expect("sort button");
        assert!(
            search.origin.y == filters.origin.y
                || (search.origin.y - filters.origin.y).abs() < px(24.0)
        );
        assert!(filters.origin.x < sort.origin.x);
        assert!(cx.debug_bounds("browse-filter-panel").is_none());

        click(&mut cx, "browse-filters");
        let panel = cx
            .debug_bounds("browse-filter-panel")
            .expect("filter panel");
        // Pop-down: narrower than the content and right-aligned.
        assert!(panel.size.width <= px(600.0));
        // ALL options: first and last numeric ranges plus facets.
        assert!(cx.debug_bounds("browse-range-0").is_some());
        assert!(cx.debug_bounds("browse-range-11").is_some());
        assert!(cx.debug_bounds("browse-brand-trigger").is_some());
        assert!(cx.debug_bounds("browse-reviewer-trigger").is_some());
        assert!(cx.debug_bounds("browse-quality-0").is_some());
        // Backdrop click (bottom-left, away from the panel) closes it.
        let backdrop = cx.debug_bounds("browse-panel-backdrop").expect("backdrop");
        let away = gpui::point(backdrop.origin.x + px(20.0), backdrop.bottom() - px(20.0));
        cx.simulate_mouse_down(away, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("browse-filter-panel").is_none());

        click(&mut cx, "browse-sort-menu");
        assert!(cx.debug_bounds("browse-sort-panel").is_some());
        assert!(cx.debug_bounds("browse-sort-trigger").is_some());
        click(&mut cx, "browse-sort-menu");
        assert!(cx.debug_bounds("browse-sort-panel").is_none());

        // Narrow: the panel stacks full-width under the header.
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        click(&mut cx, "browse-filters");
        let panel = cx
            .debug_bounds("browse-filter-panel")
            .expect("stacked panel");
        assert!(panel.size.width > px(300.0));
        let header = cx.debug_bounds("browse-header").expect("header");
        assert!(panel.origin.y >= header.bottom());
    }

    #[gpui::test]
    async fn phone_filters_and_data_eq_keep_the_selected_measurement(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            catalog["A Pair"]["measurements"]["alt"]["license"] =
                "https://example.org/vendor-license".into();
            app.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "browse-filters");
        click(&mut cx, "browse-quality-0");
        click(&mut cx, "browse-show-results");
        window
            .update(&mut cx, |app, _, _| {
                let names: Vec<_> = app
                    .browse_rows("")
                    .unwrap()
                    .into_iter()
                    .map(|row| row.name)
                    .collect();
                assert_eq!(names.len(), 5);
                assert!(!names.iter().any(|name| name == "F Free"));
            })
            .unwrap();
        click(&mut cx, "browse-search");
        cx.simulate_input("a pair");
        cx.simulate_keystrokes("enter");
        click(&mut cx, "open-speaker-info");
        assert!(cx.debug_bounds("speaker-info-model").is_some());
        click(&mut cx, "speaker-measurement-license");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.org/vendor-license")
        );
        click(&mut cx, "speaker-info-compare");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Compare);
                let pair = app.compare.request().unwrap().measurements;
                assert!(
                    pair.iter().all(|measurement| measurement.origin == "Vendor"
                        && measurement.speaker == "A Pair")
                );
                assert_eq!(
                    pair.map(|measurement| measurement.version),
                    ["alt", "alt_eq"]
                );
            })
            .unwrap();
        for _ in 0..3 {
            click(&mut cx, "navigation-back");
        }
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Browse);
                assert_eq!(app.browse.query, "a pair");
                assert_eq!(app.browse.search.active_filters(), 1);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn saved_catalog_starts_browse_and_statistics_without_a_key(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let state = LocalState::open(Some(directory.path()));
        let cache = state
            .catalog_cache_path(crate::published_catalog::CatalogFile::Speakers)
            .unwrap();
        crate::preferences::replace_file(&cache, crate::analytics::FIXTURE.as_bytes()).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(state, cx);
            app.page = Page::Browse;
            app.load_catalog(cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "browse-search");
        cx.simulate_input("a pair");
        cx.simulate_keystrokes("enter");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.catalog_freshness,
                    super::super::catalogs::CatalogFreshness::Saved
                );
                assert_eq!(app.catalog_load, LoadState::Loaded);
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
                assert_eq!(app.selected_version.as_deref(), Some("alt"));
                assert!(app.pictures_only());
            })
            .unwrap();
        click(&mut cx, "navigation-back");
        click(&mut cx, "open-explore");
        click(&mut cx, "explore-pareto");
        assert!(cx.debug_bounds("statistics-chart").is_some());
    }

    #[gpui::test]
    async fn browse_search_opens_and_restores_a_fixture_plot(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let fixture =
            serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                .expect("fixture JSON");
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.current_section = PlotSection::CEA2034;
            app.speakers = vec!["Genelec 8351A".into(), "KEF R3".into()];
            app.speakers_load_state = LoadState::Loaded;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.versions = vec!["asr".into()];
            app.versions_load_state = LoadState::Loaded;
            app.cea2034_curves =
                extract_cea2034_curves_original(&fixture, "CEA2034").expect("CEA2034 curves");
            app.cea_plot = Some(parse_plot(&fixture).expect("CEA2034 plot"));
            app.data_load_state = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        click(&mut cx, "browse-search");
        cx.simulate_input("r3 kef");
        cx.simulate_keystrokes("enter");
        let (page, center) = window
            .update(&mut cx, |app, _, _| {
                let center = app
                    .frequency_inspection
                    .bounds
                    .get()
                    .expect("rendered chart")
                    .center();
                (app.page, center)
            })
            .expect("read full plot");
        assert_eq!(page, Page::Speaker);
        cx.simulate_mouse_move(center, None, Modifiers::default());
        cx.simulate_event(PinchEvent {
            position: center,
            delta: 0.5,
            phase: TouchPhase::Moved,
            modifiers: Modifiers::default(),
        });
        assert!(
            window
                .update(&mut cx, |app, _, _| app.freq_spl_zoom.is_zoomed())
                .expect("pinch zoom")
        );
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        click(&mut cx, "cea-notes-toggle");
        assert!(cx.debug_bounds("cea-notes-list").is_some());
        click(&mut cx, "cea-notes-toggle");
        assert!(cx.debug_bounds("cea-notes-list").is_none());
        assert!(
            window
                .update(&mut cx, |app, _, _| app.freq_spl_zoom.is_zoomed())
                .expect("return to the zoomed chart")
        );
        click(&mut cx, "reset-plot-view");
        assert!(
            !window
                .update(&mut cx, |app, _, _| app.freq_spl_zoom.is_zoomed())
                .expect("reset view")
        );
        let center = window
            .update(&mut cx, |app, _, _| {
                app.frequency_inspection.bounds.get().unwrap().center()
            })
            .unwrap();
        let send_touch = |cx: &mut VisualTestContext, phase, dx| {
            let mut position = center;
            position.x += px(dx);
            cx.simulate_event(PointerEvent {
                phase,
                device: PointerDevice::Touch,
                pointer_id: 1,
                timestamp_ns: 0,
                position,
                pressure: None,
                buttons: Vec::new(),
                modifiers: Modifiers::default(),
            });
            cx.run_until_parked();
        };
        send_touch(&mut cx, PointerPhase::Down, -42.0);
        send_touch(&mut cx, PointerPhase::Move, 36.0);
        let cursor = window
            .update(&mut cx, |app, _, _| app.active_frequency_cursor())
            .unwrap();
        assert!(cursor.is_some_and(|f| f > 632.4));
        // iOS sends a synthetic mouse probe during a horizontal finger drag.
        cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap(),
            cursor
        );
        send_touch(&mut cx, PointerPhase::Move, 112.0);
        send_touch(&mut cx, PointerPhase::Up, 112.0);
        assert!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap()
                > cursor
        );
        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").is_some());
        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").is_none());
        click(&mut cx, "plot-inspect-toggle");
        assert!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap()
                .is_none()
        );

        cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let before = window
            .update(&mut cx, |app, _, _| app.active_frequency_cursor())
            .unwrap();
        assert!(before.is_some());
        cx.simulate_keystrokes("right");
        assert!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap()
                > before
        );
        click(&mut cx, "plot-inspect-toggle");
        cx.simulate_event(PinchEvent {
            position: center,
            delta: 1.0,
            phase: TouchPhase::Moved,
            modifiers: Modifiers::default(),
        });
        let before = window
            .update(&mut cx, |app, _, _| app.freq_spl_zoom.x_domain())
            .unwrap();
        send_touch(&mut cx, PointerPhase::Down, 0.0);
        send_touch(&mut cx, PointerPhase::Move, 70.0);
        send_touch(&mut cx, PointerPhase::Up, 70.0);
        let after = window
            .update(&mut cx, |app, _, _| app.freq_spl_zoom.x_domain())
            .unwrap();
        assert!(after.0 < before.0 && after.1 < before.1);
        assert!(((after.1 / after.0) - (before.1 / before.0)).abs() < 1e-7);

        click(&mut cx, "navigation-back");
        let (page, query) = window
            .update(&mut cx, |app, _, _| (app.page, app.browse.query.clone()))
            .expect("read browsing state");
        assert_eq!(page, Page::Browse);
        assert_eq!(query, "r3 kef");
    }
}
