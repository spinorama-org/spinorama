use super::SpinoramaApp;
use super::compare::{MeasurementTarget, Picker};
use super::headphones::HeadphoneList;
use super::icons::WebsiteIcon;
use super::product_workspace::Section;
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::catalog::{MeasurementRef, origin_label, version_label};
use crate::eq::EqKind;
use crate::speaker_search::SpeakerSearch;
use crate::types::{LoadState, PlotSection};
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, Edges, ElementId, FontWeight,
    HighlightStyle, MouseButton, ObjectFit, Pixels, Point, RenderImage, Rgba, Role, ScrollStrategy,
    Stateful, StyledText, UniformListDecoration, UniformListScrollHandle, WeakEntity, Window, div,
    img, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{
    AppShell, Badge, BadgeSize, BadgeVariant, BreadcrumbItem, BreadcrumbSeparator, Breadcrumbs,
    Button, ButtonSet, ButtonSetOption, ButtonSetSize, ButtonSetTheme, ButtonSize, ButtonVariant,
    EmptyState, IconButton, IconButtonSize, IconButtonVariant, Input, SearchBar, Select,
    SelectOption, SelectSize, Spinner, SpinnerSize,
};
use std::collections::{HashMap, VecDeque};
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

// Compact windows keep primary destinations in the footer.
// Expanded desktops dock a collapsible left navigation rail.
pub(super) const DESKTOP_NAV_MIN_WIDTH: f32 = 600.0;
pub(super) const DESKTOP_RAIL_MIN_WIDTH: f32 = 1024.0;
const DESKTOP_RAIL_OPEN_WIDTH: f32 = 232.0;
const DESKTOP_RAIL_COLLAPSED_WIDTH: f32 = 56.0;
const MOBILE_NAV_HEIGHT: f32 = 56.0;
const BREADCRUMB_HEIGHT: f32 = 28.0;

pub(super) fn dismiss_text_input(window: &mut Window, cx: &mut App) {
    window.blur(cx);
    #[cfg(target_os = "android")]
    gpui_android::hide_keyboard();
    #[cfg(target_os = "ios")]
    gpui_ios::hide_keyboard();
    #[cfg(target_family = "wasm")]
    super::text_input::hide_web_keyboard();
    #[cfg(not(any(target_os = "android", target_os = "ios", target_family = "wasm")))]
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
    Saved,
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

#[derive(Clone, Copy, PartialEq)]
enum CrumbTarget {
    Home,
    Catalog(ProductGallery),
    Product(bool),
    Statistics,
    Analysis,
    Settings,
    Page(Page),
}

#[derive(Clone, Copy)]
enum Destination {
    Page(Page),
    Pareto,
    Equalizer(EqKind),
}

#[derive(Clone, Copy)]
struct NavigationItem {
    id: &'static str,
    text: crate::strings::Text,
    destination: Destination,
}

impl NavigationItem {
    const fn page(id: &'static str, text: crate::strings::Text, page: Page) -> Self {
        Self {
            id,
            text,
            destination: Destination::Page(page),
        }
    }
}

const BROWSE: NavigationItem =
    NavigationItem::page("sidebar-browse", crate::strings::Text::Speakers, Page::Browse);
const COMPARE: NavigationItem =
    NavigationItem::page("open-compare", crate::strings::Text::Compare, Page::Compare);
const EXPLORE: NavigationItem =
    NavigationItem::page("open-explore", crate::strings::Text::Explore, Page::Explore);
const SETTINGS: NavigationItem = NavigationItem::page(
    "open-settings",
    crate::strings::Text::Settings,
    Page::Settings,
);
const SIMILAR: NavigationItem = NavigationItem::page(
    "explore-similar",
    crate::strings::Text::SimilarSpeakers,
    Page::Similar,
);
const RANKING: NavigationItem = NavigationItem::page(
    "explore-ranking",
    crate::strings::Text::SpeakerRanking,
    Page::Ranking,
);
const STATISTICS: NavigationItem = NavigationItem::page(
    "explore-statistics",
    crate::strings::Text::Statistics,
    Page::Statistics,
);
const PARETO: NavigationItem = NavigationItem {
    id: "explore-pareto",
    text: crate::strings::Text::ParetoValueChart,
    destination: Destination::Pareto,
};
const SPEAKER_EQ: NavigationItem = NavigationItem {
    id: "explore-speaker-eq",
    text: crate::strings::Text::SpeakerEq,
    destination: Destination::Equalizer(EqKind::Speaker),
};
const HEADPHONES: NavigationItem = NavigationItem::page(
    "menu-headphones",
    crate::strings::Text::Headphones,
    Page::HeadphoneBrowse,
);
const HEADPHONE_RANKING: NavigationItem = NavigationItem::page(
    "explore-headphone-ranking",
    crate::strings::Text::HeadphoneRanking,
    Page::HeadphoneRanking,
);
const ROOM_FIT: NavigationItem = NavigationItem::page(
    "explore-room-fit",
    crate::strings::Text::RoomFit,
    Page::RoomFit,
);
const HELP: NavigationItem = NavigationItem::page(
    "explore-help",
    crate::strings::Text::HelpAndLinks,
    Page::Help,
);
const SAVED: NavigationItem =
    NavigationItem::page("open-saved", crate::strings::Text::Saved, Page::Saved);
const ROOTS: [NavigationItem; 4] = [BROWSE, HEADPHONES, COMPARE, EXPLORE];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum SavedCategory {
    #[default]
    Products,
    Views,
    Measurements,
    Eq,
    Downloads,
}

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
    pub(super) filter_draft: Option<SpeakerSearch>,
    pub(super) range_index: usize,
    pub(super) grid: bool,
    pub(super) kind: Option<ProductGallery>,
    pub(super) page: usize,
    pub(super) return_measurement: Option<MeasurementRef>,
    /// Product pictures for the Browse gallery (unused by other lists).
    pub(super) pictures: ProductPictures,
    pub(super) cached_rows: Option<CachedBrowseRows>,
}

/// One product picture in the Browse gallery.
#[derive(Clone)]
pub(super) enum ProductPicture {
    Loading,
    Ready {
        image: Arc<RenderImage>,
        light_background: bool,
    },
    Unavailable,
}

pub(super) struct ProductLayout {
    pub(super) columns: usize,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) gap: f32,
}

impl ProductLayout {
    pub(super) fn new(available: f32, grid: bool, control_gap: f32) -> Self {
        let gap = if grid { control_gap } else { 0.0 };
        let columns = if grid {
            (((available + gap) / (160.0 + gap)).floor() as usize).clamp(1, 6)
        } else {
            1
        };
        Self {
            columns,
            width: (available - gap * (columns - 1) as f32) / columns as f32,
            // Leave enough height for title + 3-line score summary without clipping.
            height: if grid { 228.0 + gap } else { 88.0 },
            gap,
        }
    }
}

pub(super) fn product_thumbnail(
    picture: Option<&ProductPicture>,
    kind: ProductGallery,
    grid: bool,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let thumbnail = div()
        .flex_none()
        .when(grid, |el| el.w_full().h(px(112.0)))
        .when(!grid, |el| el.size(px(56.0)).rounded_md())
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .bg(theme.surface_hover)
        .text_color(theme.text_secondary);
    match picture {
        Some(ProductPicture::Ready {
            image,
            light_background,
        }) => thumbnail.child(
            img(image.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .when(
                    *light_background && theme.variant == gpui_ui_kit::theme::ThemeVariant::Dark,
                    |image| image.opacity(0.8),
                ),
        ),
        _ => {
            let icon = match kind {
                ProductGallery::Speakers => WebsiteIcon::Speaker,
                ProductGallery::Headphones => WebsiteIcon::Headphones,
            };
            thumbnail.child(
                icon.element(px(if grid { 44.0 } else { 24.0 }))
                    .text_color(theme.text_muted),
            )
        }
    }
}

/// Bounded picture cache for the Browse gallery: only visible cards
/// load, at most a few at a time (mirrors the graph gallery).
#[derive(Default)]
pub(super) struct ProductPictures {
    visible: Vec<String>,
    recent: VecDeque<String>,
    pub(super) loaded: Rc<HashMap<String, ProductPicture>>,
    in_flight: usize,
}

/// Keep recently departed cards in order so reversing a scroll reuses their previews.
pub(super) fn remember_departed<T: Eq + Clone>(
    recent: &mut VecDeque<T>,
    previous: &[T],
    next: &[T],
    limit: usize,
) {
    recent.retain(|item| !next.contains(item));
    recent.extend(previous.iter().filter(|item| !next.contains(item)).cloned());
    recent.drain(..recent.len().saturating_sub(limit));
}

/// Load visible rows first, then one adjacent row in each direction.
fn viewport_items(rows: Range<usize>, columns: usize, len: usize) -> impl Iterator<Item = usize> {
    let start = (rows.start * columns).min(len);
    let end = (rows.end * columns).min(len);
    (start..end)
        .chain(end..(end + columns).min(len))
        .chain(start.saturating_sub(columns)..start)
}

/// Which catalogue gallery a picture cache belongs to.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) enum ProductGallery {
    Speakers,
    Headphones,
}

struct VisibleCatalogCards {
    app: WeakEntity<SpinoramaApp>,
    rows: Rc<[BrowseRow]>,
    columns: usize,
}

impl UniformListDecoration for VisibleCatalogCards {
    fn compute(
        &self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let mut speakers = Vec::new();
        let mut headphones = Vec::new();
        for i in viewport_items(range, self.columns, self.rows.len()) {
            let row = &self.rows[i];
            match row.kind {
                ProductGallery::Speakers => speakers.push(row.name.clone()),
                ProductGallery::Headphones => headphones.push(row.name.clone()),
            }
        }
        let app = self.app.clone();
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| {
                app.update_product_visibility(ProductGallery::Speakers, speakers, cx);
                app.update_product_visibility(ProductGallery::Headphones, headphones, cx);
            });
        });
        div().size_0().into_any_element()
    }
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
        let names = viewport_items(rows, self.columns, self.names.len())
            .map(|i| self.names[i].clone())
            .collect();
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
    // Staged photos retain their punctuation. Replace separators to keep one path component.
    let filename = name.replace(['/', '\\'], "_");
    format!(
        "{}pictures/{}.webp",
        crate::catalog::SITE,
        urlencoding::encode(&filename)
    )
}

impl SpeakerListState {
    pub(super) fn invalidate_rows(&mut self) {
        self.cached_rows = None;
    }

    pub(super) fn reset_scroll(&mut self) {
        self.page = 1;
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    pub(super) fn filter_search(&self) -> &SpeakerSearch {
        self.filter_draft.as_ref().unwrap_or(&self.search)
    }

    pub(super) fn edit_filters(&mut self) -> &mut SpeakerSearch {
        self.filter_draft.get_or_insert_with(|| self.search.clone())
    }

    pub(super) fn apply_filters(&mut self) {
        if let Some(search) = self.filter_draft.take()
            && search != self.search
        {
            self.search = search;
            self.reset_scroll();
        }
    }

    pub(super) fn restore(&mut self, params: &crate::links::Params) {
        self.panel = None;
        self.filter_draft = None;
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

#[derive(PartialEq)]
struct BrowseQuery {
    text: String,
    kind: Option<ProductGallery>,
    speakers: SpeakerSearch,
    headphones: super::headphones::HeadphoneFilters,
}

#[derive(Clone)]
struct BrowseResults {
    rows: Rc<[BrowseRow]>,
    max_details_height: f32,
    errors: Vec<String>,
}

pub(super) struct CachedBrowseRows {
    query: BrowseQuery,
    results: BrowseResults,
}

struct BrowseRow {
    kind: ProductGallery,
    name: String,
    brand: String,
    model: String,
    price: Option<f64>,
    score: Option<f64>,
    bass: Option<f64>,
    flatness: Option<f64>,
    power: String,
    shape: String,
    sensitivity: Option<f64>,
    spl: Option<String>,
    icon_levels: [u8; 3],
    measurements: Vec<MeasurementRef>,
    sort_value: f64,
}

impl BrowseRow {
    fn description(&self) -> String {
        [
            (!self.shape.is_empty()).then(|| self.shape.clone()),
            (self.kind == ProductGallery::Headphones && !self.power.is_empty())
                .then(|| crate::speaker_search::category_label(&self.power).to_owned()),
            self.price.map(|price| format!("USD {price:.0}")),
            self.score
                .map(|score| format!("{} {score:.1}", self.score_label())),
            self.bass.map(|bass| format!("Bass extension {bass:.0} Hz")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    fn card_details_height(&self) -> f32 {
        // Virtualized grid rows share a height. Reserve only the spec lines a result uses.
        let missing = [
            self.price.is_none(),
            self.score.is_none(),
            self.bass.is_none(),
            self.flatness.is_none(),
            self.power.is_empty() && self.shape.is_empty(),
            self.sensitivity.is_none(),
            self.spl.is_none(),
            self.measurements.is_empty(),
        ]
        .into_iter()
        .filter(|absent| *absent)
        .count();
        CATALOG_CARD_DETAILS_HEIGHT - missing as f32 * CATALOG_SPEC_LINE_HEIGHT
    }

    fn score_label(&self) -> &'static str {
        match self.kind {
            ProductGallery::Speakers => "Tonality",
            ProductGallery::Headphones => "Score",
        }
    }
}

// Identity, four metrics, three secondary rows, and the footer at the grid's minimum width.
// The published product photos are 340 × 510 and the website cards are 300 px wide.
const CATALOG_PORTRAIT_RATIO: f32 = 0.92;
const CATALOG_CARD_WIDTH: f32 = 248.0;
const CATALOG_CARD_DETAILS_HEIGHT: f32 = 306.0;
const CATALOG_SPEC_LINE_HEIGHT: f32 = 22.0;

fn price_tier(price: f64) -> &'static str {
    if price <= 200.0 {
        "$"
    } else if price <= 500.0 {
        "$$"
    } else {
        "$$$"
    }
}

fn catalog_value(prefix: &str, value: &str, unit: &str, color: Option<Rgba>) -> StyledText {
    StyledText::new(format!("{prefix}{value}{unit}")).with_highlights([(
        prefix.len()..prefix.len() + value.len(),
        HighlightStyle {
            color: color.map(Into::into),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        },
    )])
}

fn catalog_card(
    row: &BrowseRow,
    index: usize,
    picture: Option<&ProductPicture>,
    (grid, width): (bool, f32),
    app: &WeakEntity<SpinoramaApp>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let kind = row.kind;
    let name = row.name.clone();
    let label = format!("{}. {}", row.name, row.description());
    let entity = app.clone();
    let open = move |window: &mut Window, cx: &mut App| {
        dismiss_text_input(window, cx);
        let _ = entity.update(cx, |app, cx| app.open_browse_result(kind, name.clone(), cx));
    };
    let accessible = open.clone();
    let keyboard = open.clone();
    let selector = match kind {
        ProductGallery::Speakers => "browse-speaker",
        ProductGallery::Headphones => "browse-headphone",
    };
    let card = div()
        .id((selector, index))
        .debug_selector(move || format!("{selector}-{index}"))
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .w(px(width))
        .min_w_0()
        .flex_none()
        .flex()
        .overflow_hidden()
        .border_color(theme.border)
        .bg(theme.surface)
        .cursor_pointer()
        .hover(|el| el.bg(theme.surface_hover))
        .focus(|el| el.border_color(theme.focus_ring))
        .on_click(move |_, window, cx| open(window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            accessible(window, cx)
        })
        .on_key_down(move |event, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                keyboard(window, cx);
                cx.stop_propagation();
            }
        });
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    let card = card.when(index == 0, |el| {
        el.relative().children(crate::ui_bench::anchor(
            crate::ui_bench::Workload::Browse,
            cx,
        ))
    });
    if !grid {
        return card
            .items_center()
            .px_2()
            .border_b_1()
            .child(product_thumbnail(picture, kind, false, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(row.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(row.description()),
                    ),
            );
    }
    let spec_row = |id: &'static str, leading: AnyElement, text: StyledText| {
        div()
            .h(px(CATALOG_SPEC_LINE_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_sm()
            .line_height(px(CATALOG_SPEC_LINE_HEIGHT))
            .child(leading)
            .child(
                div()
                    .id(format!("{id}-text-{index}"))
                    .debug_selector(move || format!("{id}-text-{index}"))
                    .min_w_0()
                    .truncate()
                    .child(text),
            )
    };
    let spec = |id: &'static str, icon: WebsiteIcon, color: Rgba, text: StyledText| {
        spec_row(
            id,
            icon.element(px(20.0))
                .flex_none()
                .text_color(color)
                .into_any_element(),
            text,
        )
    };
    let power = match row.power.as_str() {
        "active" => "Active",
        "passive" => "Passive",
        "wireless" => "Wireless",
        "wired" => "Wired",
        other => other,
    };
    let equipment = [row.shape.as_str(), power]
        .into_iter()
        .filter(|label| !label.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let body = card
        .w_full()
        .flex_1()
        .flex_col()
        .child(
            product_thumbnail(picture, kind, true, cx)
                .h(px(width * CATALOG_PORTRAIT_RATIO))
                .bg(theme.surface),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap_2()
                .px_3()
                .py_2()
                .child(
                    div().flex().items_center().flex_none().gap_3().child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .children((!row.brand.is_empty()).then(|| {
                                div()
                                    .truncate()
                                    .text_size(gpui::rems(0.8))
                                    .line_height(px(20.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_secondary)
                                    .child(row.brand.to_uppercase())
                            }))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(gpui::rems(1.05))
                                    .line_height(px(24.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(row.model.clone()),
                            ),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .border_t_1()
                        .pt_2()
                        .border_color(theme.border)
                        .flex_none()
                        .children(row.price.map(|price| {
                            let tier = div()
                                .min_w(px(20.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child(price_tier(price))
                                .into_any_element();
                            spec_row(
                                "catalog-price",
                                tier,
                                catalog_value("Price: ", &format!("USD {price:.0}"), "", None),
                            )
                        }))
                        .children(row.score.map(|score| {
                            spec(
                                "catalog-score",
                                WebsiteIcon::VolumeDanger(row.icon_levels[0]),
                                theme.error,
                                catalog_value(
                                    &format!("{}: ", row.score_label()),
                                    &format!("{score:.1}"),
                                    "",
                                    Some(theme.accent),
                                ),
                            )
                        }))
                        .children(row.bass.map(|bass| {
                            spec(
                                "catalog-bass",
                                WebsiteIcon::VolumeInfo(row.icon_levels[1]),
                                theme.info,
                                catalog_value(
                                    "Bass extension: ",
                                    &format!("{bass:.0}"),
                                    " Hz",
                                    None,
                                ),
                            )
                        }))
                        .children(row.flatness.map(|value| {
                            spec(
                                "catalog-flatness",
                                WebsiteIcon::VolumeSuccess(row.icon_levels[2]),
                                theme.success,
                                catalog_value(
                                    "Flatness: ",
                                    &format!("±{:.1}", value.abs()),
                                    " dB",
                                    None,
                                ),
                            )
                        })),
                )
                .when(
                    !equipment.is_empty() || row.spl.is_some() || row.sensitivity.is_some(),
                    |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .gap(px(2.0))
                                .border_t_1()
                                .pt_2()
                                .border_color(theme.border)
                                .text_color(theme.text_secondary)
                                .children((!equipment.is_empty()).then(|| {
                                    spec(
                                        "catalog-power",
                                        WebsiteIcon::Circle,
                                        theme.success,
                                        StyledText::new(equipment),
                                    )
                                }))
                                .children(row.sensitivity.map(|sensitivity| {
                                    spec(
                                        "catalog-sensitivity",
                                        WebsiteIcon::Sensitivity,
                                        theme.text_secondary,
                                        catalog_value(
                                            "Sensitivity: ",
                                            &format!("{sensitivity:.1}"),
                                            " dB",
                                            None,
                                        ),
                                    )
                                }))
                                .children(row.spl.as_deref().map(|spl| {
                                    let text = if let Some((label, value)) = spl.split_once(": ")
                                        && let Some((value, unit)) = value.split_once(' ')
                                    {
                                        catalog_value(
                                            &format!("{label}: "),
                                            value,
                                            &format!(" {unit}"),
                                            None,
                                        )
                                    } else {
                                        StyledText::new(spl.to_owned())
                                    };
                                    spec("catalog-spl", WebsiteIcon::CircleDot, theme.success, text)
                                })),
                        )
                    },
                ),
        );
    div()
        .id(("catalog-grid-card", index))
        .debug_selector(move || format!("catalog-grid-card-{index}"))
        .w(px(width))
        .flex_none()
        .flex()
        .flex_col()
        .rounded(px(12.0))
        .bg(theme.surface)
        .when(!theme.variant.is_dark(), |el| el.shadow_sm())
        .hover(|el| el.border_color(theme.border_hover))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .child(body)
        .when(!row.measurements.is_empty(), |el| {
            el.child(
                div()
                    .id(("catalog-measurements", index))
                    .debug_selector(move || format!("catalog-measurements-{index}"))
                    .flex()
                    .justify_center()
                    .flex_none()
                    .border_t_1()
                    .border_color(theme.border)
                    .p_1()
                    .child(catalog_measurements(
                        row,
                        index,
                        width - 10.0,
                        app,
                        window,
                        cx,
                    )),
            )
        })
}

fn catalog_measurements(
    row: &BrowseRow,
    index: usize,
    width: f32,
    app: &WeakEntity<SpinoramaApp>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut style = window.text_style();
    style.font_family = cx.theme().font_family.clone();
    let measure = |label: &str| {
        f32::from(
            window
                .text_system()
                .shape_line(
                    label.to_owned().into(),
                    window.rem_size() * 0.75,
                    &[style.to_run(label.len())],
                    None,
                )
                .width,
        )
    };
    let single = row.measurements.len() == 1;
    let padding = cx.design().spacing.control_padding_x * 1.4 + 2.0;
    let labels: Vec<_> = row
        .measurements
        .iter()
        .map(|measurement| {
            let mut origin = origin_label(&measurement.origin, &measurement.version, !single);
            if single && measure(origin) + 46.0 > width {
                origin = origin_label(&measurement.origin, &measurement.version, true);
            }
            let duplicate = row.measurements.iter().any(|other| {
                other.version != measurement.version && other.origin == measurement.origin
            });
            let label = if duplicate && !measurement.origin.eq_ignore_ascii_case("misc") {
                format!("{origin} · {}", version_label(&measurement.version))
            } else {
                origin.to_owned()
            };
            let accessory = if super::icons::source_logo(&measurement.origin).is_some() {
                24.0
            } else {
                0.0
            };
            let available = width - padding - accessory;
            if single && measure(&label) > available {
                let ends: Vec<_> = label.char_indices().map(|(index, _)| index).collect();
                let fit = ends
                    .partition_point(|&end| measure(&format!("{}…", &label[..end])) <= available);
                format!("{}…", &label[..ends[fit.saturating_sub(1)]])
            } else {
                label
            }
        })
        .collect();
    let fit = labels
        .iter()
        .zip(&row.measurements)
        .map(|(label, source)| {
            measure(label)
                + padding
                + if super::icons::source_logo(&source.origin).is_some() {
                    24.0
                } else {
                    0.0
                }
                + 4.0
        })
        .sum::<f32>()
        <= width;
    let kind = row.kind;
    let app = app.clone();
    let open = move |measurement: MeasurementRef, window: &mut Window, cx: &mut App| {
        dismiss_text_input(window, cx);
        let _ = app.update(cx, |app, cx| {
            app.open_browse_measurement(kind, measurement.clone(), cx);
        });
    };
    if labels.len() == 1 || fit {
        return div()
            .flex()
            .gap_1()
            .min_w_0()
            .overflow_hidden()
            .children(
                row.measurements
                    .iter()
                    .cloned()
                    .zip(labels)
                    .enumerate()
                    .map(|(choice, (measurement, label))| {
                        let open = open.clone();
                        let mut button =
                            Button::new(format!("card-source-{index}-{choice}"), label)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .aria_label(measurement.label());
                        if let Some(logo) = super::icons::source_logo(&measurement.origin) {
                            button = button.custom_icon_left(logo);
                        }
                        div()
                            .id(("card-source-action", choice))
                            .debug_selector(move || format!("card-source-{index}-{choice}"))
                            .min_w_0()
                            .child(
                                button.on_click(move |window, cx| {
                                    open(measurement.clone(), window, cx)
                                }),
                            )
                    }),
            )
            .into_any_element();
    }
    let options = row
        .measurements
        .iter()
        .enumerate()
        .map(|(index, measurement)| SelectOption::new(index.to_string(), measurement.label()))
        .collect();
    let state = window.use_keyed_state(
        format!("catalog-sources-{kind:?}-{}", row.name),
        cx,
        |_, _| None::<usize>,
    );
    let highlighted = *state.read(cx);
    let toggle = state.clone();
    let measurements = row.measurements.clone();
    Select::new(format!("card-sources-{index}"))
        .size(SelectSize::Sm)
        .width(width.min(320.0))
        .placeholder("Measurements")
        .aria_label(format!("Measurements for {}", row.name))
        .options(options)
        .is_open(highlighted.is_some())
        .highlighted_index(highlighted)
        .on_toggle(move |opened, window, cx| {
            toggle.update(cx, |highlighted, cx| {
                *highlighted = opened.then_some(0);
                cx.notify();
            });
            window.refresh();
        })
        .on_highlight(move |index, window, cx| {
            state.update(cx, |highlighted, cx| {
                *highlighted = index;
                cx.notify();
            });
            window.refresh();
        })
        .on_change(move |choice, window, cx| {
            if let Ok(index) = choice.parse::<usize>()
                && let Some(measurement) = measurements.get(index)
            {
                open(measurement.clone(), window, cx);
            }
        })
        .into_any_element()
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
        self.root_menu_open = false;
        let already_there = match destination {
            Destination::Page(Page::Browse) => {
                self.page == Page::Browse && self.browse.kind == Some(ProductGallery::Speakers)
            }
            Destination::Page(Page::HeadphoneBrowse) => {
                self.page == Page::HeadphoneBrowse
                    || (self.page == Page::Browse
                        && self.browse.kind == Some(ProductGallery::Headphones))
            }
            Destination::Page(page) => page == self.page,
            Destination::Equalizer(kind) => self.page == Page::EqLibrary && kind == self.eq.kind,
            Destination::Pareto => false,
        };
        if already_there {
            cx.notify();
            return;
        }
        self.record_history();
        self.discard_filter_drafts();
        dismiss_text_input(window, cx);
        self.close_analysis_select();
        self.close_comparison_picker();
        self.options_menu_open = None;
        self.display_open = false;
        if self.page == Page::OpenLink {
            self.links.status = None;
        }
        match destination {
            Destination::Page(Page::Browse) => {
                self.show_catalog_kind(Some(ProductGallery::Speakers), cx);
            }
            Destination::Page(Page::Help) => self.open_help(cx),
            Destination::Page(Page::RoomFit) => self.open_room_fit(cx),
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
        }
        if matches!(
            destination,
            Destination::Page(Page::Browse | Page::HeadphoneBrowse)
        ) {
            self.retry_product_pictures(cx);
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
            Destination::Page(Page::Browse) => {
                section == Page::Browse && self.browse.kind != Some(ProductGallery::Headphones)
            }
            Destination::Page(Page::HeadphoneBrowse) => {
                section == Page::HeadphoneBrowse
                    || (section == Page::Browse
                        && self.browse.kind == Some(ProductGallery::Headphones))
            }
            Destination::Page(Page::Explore) => matches!(
                section,
                Page::Explore
                    | Page::Ranking
                    | Page::HeadphoneRanking
                    | Page::Similar
                    | Page::RoomFit
                    | Page::Statistics
                    | Page::EqLibrary
                    | Page::EqPreset
            ),
            Destination::Page(Page::Saved) => {
                matches!(section, Page::Saved | Page::LocalMeasurement)
            }
            Destination::Page(page) => section == page,
            Destination::Equalizer(kind) => {
                matches!(section, Page::EqLibrary | Page::EqPreset) && self.eq.kind == kind
            }
            Destination::Pareto => false,
        }
    }

    fn destination_icon(destination: Destination) -> WebsiteIcon {
        match destination {
            Destination::Page(Page::Browse) => WebsiteIcon::Home,
            Destination::Page(Page::HeadphoneBrowse) => WebsiteIcon::Headphones,
            Destination::Page(Page::Compare) => WebsiteIcon::Compare,
            Destination::Page(Page::Similar) => WebsiteIcon::ChartLine,
            Destination::Page(Page::Ranking | Page::HeadphoneRanking) => WebsiteIcon::Table,
            Destination::Page(Page::Statistics) | Destination::Pareto => WebsiteIcon::Statistics,
            Destination::Equalizer(_) => WebsiteIcon::Sliders,
            Destination::Page(Page::RoomFit) => WebsiteIcon::Ruler,
            Destination::Page(Page::Saved) => WebsiteIcon::Saved,
            Destination::Page(Page::Settings) => WebsiteIcon::Settings,
            Destination::Page(Page::Help) => WebsiteIcon::Help,
            _ => WebsiteIcon::Shapes,
        }
    }

    fn render_quick_customizations(&self, prefix: &'static str, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let is_dark = theme.variant.is_dark();
        let row = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_1()
                .py(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child(label),
                )
                .child(control)
        };
        let theme_button = |id: &'static str,
                            icon: WebsiteIcon,
                            selected: bool,
                            label: &'static str,
                            choice: crate::preferences::Appearance| {
            let activate = Rc::new(cx.listener(move |app, _: &(), _, cx| {
                let _ = app.local_state.update(|preferences| {
                    preferences.appearance = Some(choice);
                    preferences.theme = None;
                    Ok(())
                });
                cx.notify();
            }));
            let click = activate.clone();
            let accessible = activate.clone();
            div()
                .id(ElementId::Name(format!("{prefix}-{id}").into()))
                .debug_selector(move || format!("{prefix}-{id}"))
                .role(Role::Button)
                .aria_label(label)
                .aria_selected(selected)
                .tab_index(0)
                .w(px(30.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |el| el.bg(theme.accent_muted))
                .when(!selected, |el| el.hover(|el| el.bg(theme.surface_hover)))
                .on_click(move |_, window, cx| click(&(), window, cx))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    accessible(&(), window, cx);
                })
                .on_key_down(move |event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                        activate(&(), window, cx);
                        cx.stop_propagation();
                    }
                })
                .child(icon.element(px(14.0)).text_color(if selected {
                    theme.accent
                } else {
                    theme.text_secondary
                }))
        };
        let theme_toggle = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded_full()
            .bg(theme.muted)
            .border_1()
            .border_color(theme.border)
            .child(theme_button(
                "theme-light",
                WebsiteIcon::ThemeLight,
                !is_dark,
                "Light theme",
                crate::preferences::Appearance::Light,
            ))
            .child(theme_button(
                "theme-dark",
                WebsiteIcon::ThemeDark,
                is_dark,
                "Dark theme",
                crate::preferences::Appearance::Dark,
            ))
            .into_any_element();
        let units = self
            .section_switcher(
                if prefix == "rail" {
                    "rail-units"
                } else {
                    "menu-units"
                },
                "Units",
                [
                    (
                        crate::preferences::Units::Metric,
                        if prefix == "rail" {
                            "rail-units-metric"
                        } else {
                            "menu-units-metric"
                        },
                        "Metric",
                    ),
                    (
                        crate::preferences::Units::Imperial,
                        if prefix == "rail" {
                            "rail-units-imperial"
                        } else {
                            "menu-units-imperial"
                        },
                        "Imp",
                    ),
                ],
                self.local_state.values().units,
                cx,
                |app, units, _, _| {
                    app.update_plot_preferences(|preferences| {
                        preferences.units = units;
                        Ok(())
                    });
                },
            )
            .into_any_element();
        let columns = self
            .section_switcher(
                if prefix == "rail" {
                    "rail-columns"
                } else {
                    "menu-columns"
                },
                "Columns",
                [
                    (
                        crate::preferences::GalleryColumns::One,
                        if prefix == "rail" {
                            "rail-cols-1"
                        } else {
                            "menu-cols-1"
                        },
                        "1",
                    ),
                    (
                        crate::preferences::GalleryColumns::Two,
                        if prefix == "rail" {
                            "rail-cols-2"
                        } else {
                            "menu-cols-2"
                        },
                        "2",
                    ),
                    (
                        crate::preferences::GalleryColumns::Four,
                        if prefix == "rail" {
                            "rail-cols-4"
                        } else {
                            "menu-cols-4"
                        },
                        "4",
                    ),
                ],
                self.local_state.values().gallery_columns,
                cx,
                |app, columns, _, _| {
                    app.update_plot_preferences(|preferences| {
                        preferences.gallery_columns = columns;
                        Ok(())
                    });
                },
            )
            .into_any_element();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(row("Theme", theme_toggle))
            .child(row("Units", units))
            .child(row("Columns", columns))
    }

    fn navigation_item(
        &self,
        item: NavigationItem,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let active = self.navigation_selected(item.destination);
        let icon = Self::destination_icon(item.destination);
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
            .min_h(px(if compact { 48.0 } else { 32.0 }))
            .when(compact, |el| el.flex_col().justify_center().text_xs())
            .when(!compact, |el| el.px_2())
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
            .gap(px(if compact { 2.0 } else { 8.0 }))
            .child(icon.element(px(18.0)).flex_none().text_color(if active {
                theme.accent
            } else {
                theme.text_secondary
            }))
            .child(self.tr(item.text))
    }

    pub(super) fn section_switcher<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        choices: impl IntoIterator<Item = (T, &'static str, &'static str)>,
        selected: T,
        cx: &Context<Self>,
        change: impl Fn(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let activate = Rc::new(cx.listener(move |app, choice: &T, window, cx| {
            change(app, *choice, window, cx);
            cx.notify();
        }));
        let accessible = activate.clone();
        let choices: Rc<[_]> = choices.into_iter().collect();
        let segments = choices.clone();
        let changed = choices.clone();
        let theme = cx.theme();
        let mut group = ButtonSet::new(id)
            .theme(ButtonSetTheme {
                bg: theme.background,
                bg_selected: theme.accent_muted,
                text_color_selected: theme.accent,
                ..ButtonSetTheme::from(&*theme)
            })
            .size(ButtonSetSize::Sm)
            .options(
                choices
                    .iter()
                    .map(|(_, key, name)| ButtonSetOption::new(*key, *name))
                    .collect(),
            )
            .option_wrapper(move |i, segment| {
                let (value, key, _) = segments[i];
                let activate = accessible.clone();
                segment
                    .debug_selector(move || key.into())
                    .flex_none()
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        activate(&value, window, cx)
                    })
                    .into_any_element()
            })
            .on_change(move |key, window, cx| {
                if let Some((value, _, _)) = changed.iter().find(|(_, id, _)| *id == key.as_ref()) {
                    activate(value, window, cx);
                }
            });
        if let Some((_, key, _)) = choices.iter().find(|(value, _, _)| *value == selected) {
            group = group.selected(*key);
        }
        div()
            .id((ElementId::from(id), "group"))
            .role(Role::RadioGroup)
            .aria_label(label)
            .flex()
            .child(group)
    }

    fn render_local_measurements_section(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let entity = cx.entity().downgrade();
        let status = self.local_measurement.status.clone();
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
                .child(self.choose_import_file(cx))
            })
            .children(
                self.local_state
                    .values()
                    .imported_measurements
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| {
                        let app = entity.clone();
                        product_result_row(
                            "local-measurement",
                            index,
                            entry.name.clone(),
                            format!("{} frequency samples", entry.points.len()),
                            cx,
                            move |_, cx| {
                                let _ =
                                    app.update(cx, |app, cx| app.open_local_measurement(index, cx));
                            },
                        )
                    }),
            )
    }

    fn explore_row(
        &self,
        item: NavigationItem,
        label: &'static str,
        description: &'static str,
        icon: WebsiteIcon,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let activate = Rc::new(cx.listener(move |app, _: &(), window, cx| {
            app.open_destination(item.destination, window, cx);
        }));
        let click = activate.clone();
        let accessible = activate.clone();
        div()
            .id(item.id)
            .debug_selector(move || item.id.into())
            .role(Role::Button)
            .aria_label(label)
            .aria_description(description)
            .tab_index(0)
            .flex()
            .items_center()
            .gap_3()
            .min_h(px(52.0))
            .px_3()
            .py_2()
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .cursor_pointer()
            .hover(|el| el.bg(theme.surface_hover))
            .focus(|el| el.border_color(theme.focus_ring))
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
            .child(
                icon.element(px(18.0))
                    .flex_none()
                    .text_color(theme.text_secondary),
            )
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(description),
                    ),
            )
    }

    pub(super) fn render_explore_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let design = cx.design();
        let theme = cx.theme();
        let heading = |text: &'static str| {
            div()
                .id(text)
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(text)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .child(text)
        };
        let statistics = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("Catalog analysis"))
            .child(self.explore_row(
                STATISTICS,
                self.tr(STATISTICS.text),
                "How do measurements vary across the catalog?",
                WebsiteIcon::Statistics,
                cx,
            ))
            .child(self.explore_row(
                PARETO,
                self.tr(PARETO.text),
                "Which speakers lead on score for their price?",
                WebsiteIcon::DollarSign,
                cx,
            ))
            .child(self.explore_row(
                RANKING,
                self.tr(RANKING.text),
                "Which speakers rank highest for a measured metric?",
                WebsiteIcon::Table,
                cx,
            ))
            .child(self.explore_row(
                HEADPHONE_RANKING,
                self.tr(HEADPHONE_RANKING.text),
                "Which headphones rank highest for a measured metric?",
                WebsiteIcon::Table,
                cx,
            ));
        let tools = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("Find similar products"))
            .child(self.explore_row(
                SIMILAR,
                self.tr(SIMILAR.text),
                "Which speakers measure most like a reference?",
                WebsiteIcon::Similar,
                cx,
            ))
            .child(heading("Practical tools"))
            .child(self.explore_row(
                SPEAKER_EQ,
                "EQ library",
                "Which presets are available for a speaker or headphone?",
                WebsiteIcon::Sliders,
                cx,
            ))
            .child(self.explore_row(
                ROOM_FIT,
                self.tr(ROOM_FIT.text),
                "Which bass resonances do my room dimensions predict?",
                WebsiteIcon::Ruler,
                cx,
            ));
        let wide = self.content_width >= 730.0;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("explore-menu")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(design.spacing.card_padding))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .when(!wide, |el| el.flex_col())
                            .child(div().min_w_0().flex_1().child(statistics))
                            .child(div().min_w_0().flex_1().child(tools)),
                    ),
            )
    }

    pub(super) fn open_saved_category(&mut self, category: SavedCategory) {
        self.record_history();
        self.saved_category = category;
        self.page = Page::Saved;
    }

    pub(super) fn render_saved(&mut self, cx: &mut Context<Self>) -> Div {
        let categories = [
            (SavedCategory::Products, "saved-products", "Products"),
            (SavedCategory::Views, "saved-views-category", "Views"),
            (
                SavedCategory::Measurements,
                "saved-measurements",
                "Measurements",
            ),
            (SavedCategory::Eq, "saved-eq", "EQ"),
            (SavedCategory::Downloads, "saved-downloads", "Downloads"),
        ];
        let overview = if super::use_phone_display(self.content_width) {
            self.choose(
                "saved-category",
                None,
                self.saved_category,
                categories
                    .map(|(value, _, name)| (value, name.to_owned()))
                    .into(),
                cx,
                |app, value, _| app.open_saved_category(value),
            )
            .aria_label("Saved category")
            .into_any_element()
        } else {
            self.section_switcher(
                "saved-category",
                "Saved category",
                categories,
                self.saved_category,
                cx,
                |app, value, _, _| app.open_saved_category(value),
            )
            .into_any_element()
        };
        let body = div()
            .id("saved-body")
            .debug_selector(|| "saved-body".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .flex()
            .flex_col()
            .gap_4();
        let body = match self.saved_category {
            SavedCategory::Products => body.child(self.render_collection_section(cx)),
            SavedCategory::Views => body
                .child(self.render_saved_views(super::saved_views::SavedKind::Comparison, cx))
                .child(self.render_saved_views(super::saved_views::SavedKind::Statistics, cx)),
            SavedCategory::Measurements => body.child(self.render_local_measurements_section(cx)),
            SavedCategory::Eq => body.child(self.render_saved_presets(cx)),
            SavedCategory::Downloads => body.child(self.render_downloads(cx)),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(div().flex().p_3().child(overview))
            .child(body)
    }

    pub(super) fn has_mobile_navigation(&self) -> bool {
        !self.desktop_menu_visible
            && self.graph_search.is_none()
            && self.measurement_query.is_none()
            && match self.page {
                Page::Browse
                | Page::HeadphoneBrowse
                | Page::Ranking
                | Page::HeadphoneRanking
                | Page::Explore
                | Page::Saved => true,
                Page::Compare => !self.compare.expanded && !self.compare.saved_panel,
                _ => false,
            }
    }

    pub(super) fn desktop_rail_width(&self) -> f32 {
        if !self.desktop_rail_visible {
            0.0
        } else if self.desktop_rail_open {
            DESKTOP_RAIL_OPEN_WIDTH
        } else {
            DESKTOP_RAIL_COLLAPSED_WIDTH
        }
    }

    fn rail_navigation_selected(&self, destination: Destination, collapsed: bool) -> bool {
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
            Destination::Page(Page::Browse) => {
                section == Page::Browse && self.browse.kind != Some(ProductGallery::Headphones)
            }
            Destination::Page(Page::HeadphoneBrowse) => {
                section == Page::HeadphoneBrowse
                    || (section == Page::Browse
                        && self.browse.kind == Some(ProductGallery::Headphones))
            }
            Destination::Page(Page::Explore) => {
                section == Page::Explore
                    || (collapsed && matches!(section, Page::RoomFit | Page::HeadphoneRanking))
            }
            Destination::Page(Page::Saved) => {
                matches!(section, Page::Saved | Page::LocalMeasurement)
            }
            Destination::Page(page) => section == page,
            Destination::Equalizer(kind) => {
                matches!(section, Page::EqLibrary | Page::EqPreset) && self.eq.kind == kind
            }
            Destination::Pareto => false,
        }
    }

    fn rail_navigation_item(
        &self,
        item: NavigationItem,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let active = self.rail_navigation_selected(item.destination, collapsed);
        let icon = Self::destination_icon(item.destination);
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
            .when(collapsed, |el| el.justify_center())
            .when(!collapsed, |el| el.px_2().gap_2())
            .h(px(38.0))
            .text_sm()
            .rounded_md()
            .border_1()
            .border_color(if active {
                theme.accent_muted
            } else {
                theme.surface
            })
            .cursor_pointer()
            .hover(|el| el.bg(theme.surface_hover))
            .focus(|el| el.border_color(theme.focus_ring))
            .when(active, |el| {
                el.bg(theme.accent_muted)
                    .text_color(theme.accent)
                    .font_weight(FontWeight::SEMIBOLD)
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
            .child(icon.element(px(18.0)).flex_none().text_color(if active {
                theme.accent
            } else {
                theme.text_secondary
            }))
            .when(!collapsed, |el| {
                el.child(div().min_w_0().truncate().child(self.tr(item.text)))
            })
    }

    fn render_desktop_rail(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let collapsed = !self.desktop_rail_open;
        let width = self.desktop_rail_width();
        let toggle_icon = WebsiteIcon::Menu
            .element(px(18.0))
            .text_color(theme.text_primary);
        let search_icon = WebsiteIcon::Search
            .element(px(18.0))
            .text_color(theme.text_secondary);
        let shortcut = if cfg!(target_os = "macos") {
            "⌘K"
        } else {
            "Ctrl+K"
        };
        div()
            .id("desktop-navigation-rail")
            .debug_selector(|| "desktop-navigation-rail".into())
            .role(Role::Navigation)
            .aria_label("Spinorama navigation")
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .h(px(TOOLBAR_HEIGHT))
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .when(collapsed, |el| el.justify_center())
                    .when(!collapsed, |el| el.gap_2())
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Self::icon_control_action(
                        "desktop-rail-toggle",
                        IconButton::with_child("desktop-rail-toggle-button", toggle_icon)
                            .variant(IconButtonVariant::Ghost)
                            .size(IconButtonSize::Md),
                        if collapsed {
                            "Expand navigation"
                        } else {
                            "Collapse navigation"
                        },
                        cx,
                        |app, _, _| {
                            app.desktop_rail_open = !app.desktop_rail_open;
                        },
                    ))
                    .when(!collapsed, |el| {
                        el.child(div().flex_none().text_lg().text_color(theme.accent).child(
                            StyledText::new("SPINorama").with_highlights([(
                                0..4,
                                HighlightStyle {
                                    font_weight: Some(FontWeight::BOLD),
                                    ..Default::default()
                                },
                            )]),
                        ))
                    }),
            )
            .child(
                div()
                    .id("desktop-rail-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(!collapsed, |el| {
                        el.child(self.render_quick_customizations("rail", cx))
                            .child(div().my_1().border_b_1().border_color(theme.border))
                    })
                    .child(self.rail_navigation_item(BROWSE, collapsed, cx))
                    .child(self.rail_navigation_item(HEADPHONES, collapsed, cx))
                    .when(!collapsed, |el| {
                        el.child(self.rail_navigation_item(HEADPHONE_RANKING, collapsed, cx))
                    })
                    .child(div().my_1().border_b_1().border_color(theme.border))
                    .child(self.rail_navigation_item(COMPARE, collapsed, cx))
                    .child(self.rail_navigation_item(SIMILAR, collapsed, cx))
                    .child(self.rail_navigation_item(RANKING, collapsed, cx))
                    .child(self.rail_navigation_item(STATISTICS, collapsed, cx))
                    .child(self.rail_navigation_item(SPEAKER_EQ, collapsed, cx))
                    .when(!collapsed, |el| {
                        el.child(self.rail_navigation_item(ROOM_FIT, collapsed, cx))
                    })
                    .child(div().my_1().border_b_1().border_color(theme.border))
                    .child(self.rail_navigation_item(EXPLORE, collapsed, cx))
                    .child(self.rail_navigation_item(SAVED, collapsed, cx)),
            )
            .child(
                div()
                    .p_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(collapsed, |el| {
                        let is_dark = theme.variant.is_dark();
                        let next_icon = if is_dark {
                            WebsiteIcon::ThemeLight
                        } else {
                            WebsiteIcon::ThemeDark
                        };
                        let label = if is_dark {
                            "Switch to light theme"
                        } else {
                            "Switch to dark theme"
                        };
                        el.child(Self::icon_control_action(
                            "rail-theme-toggle",
                            IconButton::with_child(
                                "rail-theme-toggle-button",
                                next_icon.element(px(18.0)).text_color(theme.text_secondary),
                            )
                            .variant(IconButtonVariant::Ghost)
                            .size(IconButtonSize::Md),
                            label,
                            cx,
                            move |app, _, cx| {
                                let next = if is_dark {
                                    crate::preferences::Appearance::Light
                                } else {
                                    crate::preferences::Appearance::Dark
                                };
                                let _ = app.local_state.update(|preferences| {
                                    preferences.appearance = Some(next);
                                    preferences.theme = None;
                                    Ok(())
                                });
                                cx.notify();
                            },
                        ))
                    })
                    .children(
                        [SETTINGS, HELP].map(|item| self.rail_navigation_item(item, collapsed, cx)),
                    )
                    .child(if collapsed {
                        Self::icon_control_action(
                            "search-app",
                            IconButton::with_child("search-app-button", search_icon)
                                .variant(IconButtonVariant::Ghost)
                                .size(IconButtonSize::Md),
                            "Search app",
                            cx,
                            |app, window, cx| app.toggle_command_palette(window, cx),
                        )
                    } else {
                        Self::plot_control_action(
                            "search-app",
                            Button::new("search-app", format!("Search ({shortcut})"))
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .full_width(true),
                            "Search app",
                            cx,
                            |app, window, cx| app.toggle_command_palette(window, cx),
                        )
                    }),
            )
    }

    pub(super) fn render_window_frame(
        &mut self,
        body: impl IntoElement,
        insets: Edges<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let frame = div()
            .id("app-frame")
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.background)
            .text_color(theme.text_primary)
            .pt(insets.top)
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right);
        self.bind_root_orbit_second_touch(frame, cx)
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|app, _, window, cx| {
                    app.history_back(window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|app, _, window, cx| {
                    app.history_forward(window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let chord = keystroke.modifiers.platform || keystroke.modifiers.control;
                let text_input_focused = app.graph_search.is_some()
                    || app.measurement_query.is_some()
                    || app.palette_open;
                if let Some(direction) =
                    super::history::history_shortcut(keystroke, text_input_focused)
                {
                    match direction {
                        super::history::HistoryShortcut::Back => app.history_back(window, cx),
                        super::history::HistoryShortcut::Forward => app.history_forward(window, cx),
                    }
                    cx.stop_propagation();
                    return;
                }
                if app.graph_search.is_some() {
                    if keystroke.key == "escape" {
                        app.close_graph_search(window, cx);
                        cx.stop_propagation();
                    }
                } else if app.measurement_query.is_some() {
                    if keystroke.key == "escape" {
                        app.close_measurement_picker(window, cx);
                        cx.stop_propagation();
                    }
                } else if keystroke.key == "escape" && app.root_menu_open {
                    app.close_root_menu(window, cx);
                    cx.stop_propagation();
                } else if keystroke.key == "escape" && app.palette_open && app.uses_mobile_palette()
                {
                    app.close_command_palette(window, cx);
                    cx.stop_propagation();
                } else if keystroke.key == "escape"
                    && !app.palette_open
                    && (matches!(
                        app.page,
                        Page::SpeakerFilters(_) | Page::HeadphoneFilters(_)
                    ) || app.list_panel_open())
                {
                    app.navigate_back(window, cx);
                    cx.stop_propagation();
                    cx.notify();
                } else if chord && keystroke.key == "k" {
                    cx.stop_propagation();
                    app.toggle_command_palette(window, cx);
                } else if app.palette_open && !app.uses_mobile_palette() {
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
            .child({
                let mut shell = AppShell::new("spinorama-shell").aria_label("Spinorama");
                if self.palette_open && self.uses_mobile_palette() {
                    shell.content(self.render_mobile_palette(cx))
                } else {
                    if self.has_mobile_navigation() {
                        shell = shell.footer(
                            div()
                                .id("mobile-navigation")
                                .debug_selector(|| "mobile-navigation".into())
                                .role(Role::Navigation)
                                .aria_label("Spinorama navigation")
                                .h(px(MOBILE_NAV_HEIGHT - 1.0))
                                .flex()
                                .items_center()
                                .bg(theme.surface)
                                .children(ROOTS.map(|item| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(self.navigation_item(item, true, cx))
                                })),
                        );
                    }
                    let main_content = if self.desktop_rail_visible {
                        div()
                            .size_full()
                            .flex()
                            .flex_row()
                            .overflow_hidden()
                            .child(self.render_desktop_rail(cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .h_full()
                                    .overflow_hidden()
                                    .child(body),
                            )
                            .into_any_element()
                    } else {
                        body.into_any_element()
                    };
                    shell.content(main_content)
                }
            })
            .when(self.root_menu_open && !self.palette_open, |el| {
                el.child(self.render_root_menu(insets, cx))
            })
            .when(self.palette_open && !self.uses_mobile_palette(), |el| {
                el.child(self.render_command_palette(cx))
            })
    }

    fn menu_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let icon = WebsiteIcon::Menu
            .element(px(18.0))
            .text_color(cx.theme().text_primary);
        Self::icon_control_action(
            "open-root-menu",
            IconButton::with_child("open-root-menu-button", icon)
                .variant(IconButtonVariant::Outline)
                .size(IconButtonSize::Md)
                .selected(self.root_menu_open),
            "Menu",
            cx,
            |app, window, cx| {
                dismiss_text_input(window, cx);
                if app.list_panel_open() {
                    app.discard_filter_drafts();
                }
                app.close_analysis_select();
                app.close_comparison_picker();
                app.root_menu_open = !app.root_menu_open;
                if app.root_menu_open {
                    window.focus(&Button::focus_handle_for("navigation-menu-popup", cx), cx);
                }
            },
        )
        .aria_expanded(self.root_menu_open)
    }

    fn context_actions_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        Self::plot_control_action(
            "open-root-menu",
            Button::new("open-root-menu-button", "⋯")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .selected(self.root_menu_open),
            "More actions",
            cx,
            |app, window, cx| {
                dismiss_text_input(window, cx);
                if app.list_panel_open() {
                    app.discard_filter_drafts();
                }
                app.close_analysis_select();
                app.close_comparison_picker();
                app.root_menu_open = !app.root_menu_open;
                if app.root_menu_open {
                    window.focus(&Button::focus_handle_for("navigation-menu-popup", cx), cx);
                }
            },
        )
        .aria_expanded(self.root_menu_open)
    }

    pub(super) fn close_root_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.root_menu_open = false;
        window.focus(&Button::focus_handle_for("open-root-menu-button", cx), cx);
        cx.notify();
    }

    fn render_root_menu(&self, insets: Edges<Pixels>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let catalogue = self.page == Page::Browse;
        let contextual = self.uses_context_header();
        let mut content = div()
            .id("navigation-menu-options")
            .track_focus(&Button::focus_handle_for("navigation-menu-popup", cx))
            .focusable()
            .max_h(px(self.content_height.max(120.0)))
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1();
        if !contextual {
            content = content
                .child(self.render_quick_customizations("menu", cx))
                .child(div().my_1().border_b_1().border_color(theme.border));
        }
        if catalogue {
            content = content
                .child(self.section_switcher(
                    "browse-layout",
                    "Catalogue layout",
                    [
                        (true, "browse-grid", "Grid"),
                        (false, "browse-list", "List"),
                    ],
                    self.browse.grid,
                    cx,
                    |app, grid, window, cx| {
                        if app.browse.grid != grid {
                            app.browse.grid = grid;
                            app.browse.reset_scroll();
                        }
                        app.close_root_menu(window, cx);
                    },
                ))
                .child(div().my_1().border_b_1().border_color(theme.border));
        }
        if contextual || self.page == Page::Ranking {
            if let Some((label, _)) = self.back_destination() {
                content = content.child(Self::plot_control_action(
                    "navigation-back",
                    Button::new("menu-navigation-back", format!("Back to {label}"))
                        .variant(ButtonVariant::Ghost),
                    label,
                    cx,
                    |app, window, cx| {
                        app.close_root_menu(window, cx);
                        app.navigate_back(window, cx);
                    },
                ));
            }
            if matches!(
                self.page,
                Page::Speaker | Page::SpeakerInfo | Page::GraphGallery
            ) {
                content = content.children(self.speaker_link_button(false, cx)).child(
                    Self::plot_control_action(
                        "search-measurements",
                        Button::new("menu-search-measurements", "Search measurements…")
                            .variant(ButtonVariant::Ghost),
                        "Search measurements",
                        cx,
                        |app, window, cx| {
                            app.close_root_menu(window, cx);
                            app.open_measurement_search(window, cx);
                        },
                    ),
                );
                if self.speaker_section == Section::Eq {
                    content = content.child(self.speaker_eq_comparison(cx));
                }
                if self.page == Page::Speaker && self.speaker_section.is_single_graph() {
                    content = content.child(self.product_expand_button(cx));
                    if self.supports_frequency_inspection() {
                        content = content.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(Self::plot_control_action(
                                    "zoom-out-frequency",
                                    Button::new("menu-zoom-out-frequency", "−")
                                        .variant(ButtonVariant::Ghost),
                                    "Zoom out on frequency",
                                    cx,
                                    |app, window, cx| {
                                        app.close_root_menu(window, cx);
                                        app.zoom_frequency(0.5, 0.5);
                                    },
                                ))
                                .child(Self::plot_control_action(
                                    "zoom-frequency",
                                    Button::new("menu-zoom-frequency", "+")
                                        .variant(ButtonVariant::Ghost),
                                    "Zoom in on frequency",
                                    cx,
                                    |app, window, cx| {
                                        app.close_root_menu(window, cx);
                                        app.zoom_frequency(0.5, 2.0);
                                    },
                                ))
                                .child(Self::plot_control_action(
                                    "reset-plot-view",
                                    Button::new("menu-reset-plot-view", "Reset view")
                                        .variant(ButtonVariant::Ghost),
                                    "Reset plot view",
                                    cx,
                                    |app, window, cx| {
                                        app.close_root_menu(window, cx);
                                        app.reset_plot_view();
                                    },
                                )),
                        );
                    }
                }
                if (self.page == Page::Speaker && self.speaker_section.is_single_graph())
                    || (self.page == Page::GraphGallery && self.speaker_section == Section::Eq)
                {
                    content = content.child(self.product_eq_actions(
                        EqKind::Speaker,
                        self.selected_speaker.clone(),
                        cx,
                    ));
                }
            }
            if self.has_context_help() {
                content = content.child(Self::plot_control_action(
                    "context-help",
                    Button::new("menu-context-help", "Help for this screen")
                        .variant(ButtonVariant::Ghost),
                    "Help for this screen",
                    cx,
                    |app, window, cx| {
                        app.close_root_menu(window, cx);
                        app.open_context_help(cx);
                    },
                ));
            }
            content = content.child(div().my_1().border_b_1().border_color(theme.border));
            if contextual {
                content = content
                    .child(self.render_quick_customizations("menu", cx))
                    .child(div().my_1().border_b_1().border_color(theme.border));
            }
        }
        if !self.has_mobile_navigation() {
            content = content
                .child(self.navigation_item(BROWSE, false, cx))
                .child(self.navigation_item(HEADPHONES, false, cx))
                .child(self.navigation_item(HEADPHONE_RANKING, false, cx))
                .child(div().my_1().border_b_1().border_color(theme.border))
                .child(self.navigation_item(COMPARE, false, cx))
                .child(self.navigation_item(SIMILAR, false, cx))
                .child(self.navigation_item(RANKING, false, cx))
                .child(self.navigation_item(STATISTICS, false, cx))
                .child(self.navigation_item(SPEAKER_EQ, false, cx))
                .child(self.navigation_item(ROOM_FIT, false, cx))
                .child(div().my_1().border_b_1().border_color(theme.border))
                .child(self.navigation_item(EXPLORE, false, cx))
                .child(self.navigation_item(SAVED, false, cx))
                .child(div().my_1().border_b_1().border_color(theme.border));
        }
        content =
            content.children([SETTINGS, HELP].map(|item| self.navigation_item(item, false, cx)));
        content = content.child(Self::plot_control_action(
            "search-app",
            Button::new("menu-search-app", "Search app"),
            "Search app",
            cx,
            |app, window, cx| {
                app.close_root_menu(window, cx);
                app.toggle_command_palette(window, cx);
            },
        ));
        let anchor_right = self.desktop_rail_visible && contextual;
        let width = px(self.content_width.min(264.0));
        div()
            .id("root-menu")
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("root-menu-backdrop")
                    .debug_selector(|| "root-menu-backdrop".into())
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|app, _, window, cx| app.close_root_menu(window, cx))),
            )
            .child(
                div()
                    .absolute()
                    .top(insets.top + px(TOOLBAR_HEIGHT))
                    .when(!anchor_right, |el| el.left(insets.left + px(8.0)))
                    .when(anchor_right, |el| el.right(insets.right + px(8.0)))
                    .w(width)
                    .occlude()
                    .child(
                        gpui_ui_kit::Popover::new("navigation-menu")
                            .width(width)
                            .show_backdrop(false)
                            .content(content),
                    ),
            )
    }

    pub(super) fn global_navigation_height(&self) -> f32 {
        if self.has_mobile_navigation() {
            MOBILE_NAV_HEIGHT
        } else {
            0.0
        }
    }

    fn uses_context_header(&self) -> bool {
        match self.page {
            Page::Speaker => {
                self.is_native_speaker_detail()
                    && !self.product_chart_expanded
                    && !self.subplot_expanded
                    && !self.contour_values_open()
            }
            Page::HeadphoneDetail => {
                !self.product_chart_expanded && self.viewport.headphone_context_header_allowed()
            }
            Page::Compare => !self.compare.expanded && !self.compare.saved_panel,
            Page::GraphGallery | Page::SpeakerInfo | Page::Similar => true,
            _ => false,
        }
    }

    // The shell reserves one toolbar row. Each wrapped group adds a compact row.
    const PATH_ROW: f32 = 40.0;
    pub(super) const STACK_MEASUREMENT: f32 = 590.0;
    const STACK_SECTIONS: f32 = 820.0;

    fn desktop_search_visible(&self) -> bool {
        !self.uses_mobile_palette() && self.content_width >= DESKTOP_NAV_MIN_WIDTH
    }

    fn context_path_width(&self) -> f32 {
        // Leave room for trailing actions beside the measurement controls.
        let trailing = if self.desktop_search_visible() {
            72.0
        } else {
            0.0
        } + if self.display_panel_button_visible() {
            88.0
        } else {
            0.0
        };
        (self.content_width - trailing).max(200.0)
    }

    fn display_panel_button_visible(&self) -> bool {
        match self.page {
            Page::Compare => !self.compare.saved_panel && self.compare.request().is_some(),
            Page::Similar => self.similar.has_preview(),
            Page::HeadphoneDetail => {
                self.headphone_section == super::product_workspace::Section::Graphs
            }
            Page::Statistics => true,
            _ => false,
        }
    }

    pub(super) fn breadcrumb_height(&self) -> f32 {
        if self.uses_context_header() {
            return match self.page {
                Page::Speaker | Page::GraphGallery | Page::SpeakerInfo | Page::HeadphoneDetail
                    if self.context_path_width() < Self::STACK_SECTIONS =>
                {
                    Self::PATH_ROW
                }
                _ => 0.0,
            };
        }
        if self.product_path_section().is_some() {
            return if super::use_phone_display(self.content_width) {
                40.0
            } else {
                0.0
            };
        }
        if super::use_phone_display(self.content_width)
            && matches!(
                self.page,
                Page::Speaker | Page::SpeakerInfo | Page::GraphGallery | Page::HeadphoneDetail
            )
        {
            BREADCRUMB_HEIGHT
        } else {
            0.0
        }
    }

    fn command_search_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.command_search_button_sized(false, cx)
    }

    fn command_search_button_sized(&self, large: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.uses_mobile_palette() || cfg!(any(target_os = "ios", target_os = "android")) {
            Self::icon_control_action(
                "command-palette-open",
                IconButton::with_child(
                    "command-palette-open-button",
                    WebsiteIcon::Search
                        .element(px(18.0))
                        .text_color(cx.theme().text_primary),
                )
                .variant(IconButtonVariant::Outline)
                .size(if large {
                    IconButtonSize::Lg
                } else {
                    IconButtonSize::Md
                }),
                "Search app",
                cx,
                |app, window, cx| app.toggle_command_palette(window, cx),
            )
        } else {
            let shortcut = if cfg!(target_os = "macos") {
                "⌘K"
            } else {
                "Ctrl+K"
            };
            Self::plot_control_action(
                "command-palette-open",
                Button::new("command-palette-open", shortcut)
                    .size(if large {
                        ButtonSize::Lg
                    } else {
                        ButtonSize::Sm
                    })
                    .variant(ButtonVariant::Outline),
                "Search app",
                cx,
                |app, window, cx| app.toggle_command_palette(window, cx),
            )
        }
    }

    fn open_speaker(&mut self, name: String, cx: &mut Context<Self>) {
        self.record_history();
        if self
            .browse_catalog()
            .is_some_and(|catalog| catalog.default_measurement(&name).is_some())
        {
            self.open_catalog_speaker(&name, cx);
            return;
        }
        self.page = Page::Speaker;
        self.speaker_section = super::product_workspace::Section::Graphs;
        self.product_chart_expanded = false;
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
        if let Some(catalog) = self.browse_catalog() {
            matching_speakers(catalog.names(), query)
        } else {
            matching_speakers(self.speakers.iter().map(String::as_str), query)
        }
    }

    fn browse_rows(&self, query: &str) -> (Vec<BrowseRow>, Vec<String>) {
        use crate::{analytics::Rank, catalog::Metric, headphones::Sort};
        let sort = self.browse.search.sort;
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        let scope = self.browse.kind;
        if scope != Some(ProductGallery::Headphones) {
            if let Some(catalog) = self.browse_catalog() {
                match self.browse.search.search(catalog, query) {
                    Ok(speakers) => rows.extend(speakers.into_iter().map(|row| {
                        BrowseRow {
                            kind: ProductGallery::Speakers,
                            name: row.name.into(),
                            brand: row.brand.into(),
                            model: row
                                .model()
                                .unwrap_or_else(|| {
                                    row.name.strip_prefix(row.brand).unwrap_or(row.name).trim()
                                })
                                .into(),
                            price: row.value(Metric::Price),
                            score: row
                                .value(Metric::Score)
                                .filter(|_| row.score_is_meaningful()),
                            bass: row.value(Metric::Lfx),
                            flatness: row.value(Metric::Flatness),
                            power: row.power.into(),
                            shape: String::new(),
                            sensitivity: (row.power == "passive")
                                .then(|| row.card_sensitivity())
                                .flatten(),
                            spl: row
                                .spl_ratings()
                                .next()
                                .map(|(label, value)| format!("{label}: {value:.0} dB")),
                            icon_levels: row.card_icon_levels(),
                            measurements: catalog.published_measurements(row.name).collect(),
                            sort_value: sort.score(row),
                        }
                    })),
                    Err(error) => errors.push(error),
                }
            } else {
                rows.extend(
                    self.browse_matches(query)
                        .into_iter()
                        .map(|name| BrowseRow {
                            kind: ProductGallery::Speakers,
                            model: name.clone(),
                            name,
                            brand: String::new(),
                            price: None,
                            score: None,
                            bass: None,
                            flatness: None,
                            power: String::new(),
                            shape: String::new(),
                            sensitivity: None,
                            spl: None,
                            icon_levels: [0; 3],
                            measurements: Vec::new(),
                            sort_value: f64::NEG_INFINITY,
                        }),
                );
            }
        }
        if scope != Some(ProductGallery::Speakers)
            && let Some(catalog) = &self.headphones.catalog
        {
            match self.headphones.browse.rows_for_query(catalog, query) {
                Ok(headphones) => rows.extend(headphones.into_iter().map(|(name, row)| {
                    BrowseRow {
                        kind: ProductGallery::Headphones,
                        name: name.into(),
                        brand: row.brand.clone(),
                        model: name.strip_prefix(&row.brand).unwrap_or(name).trim().into(),
                        price: row.price(),
                        score: row.score,
                        bass: None,
                        flatness: None,
                        power: row.connectivity.clone(),
                        shape: crate::headphones::Facet::Category.display(&row.shape),
                        sensitivity: None,
                        spl: None,
                        icon_levels: [3, 0, 0],
                        measurements: row
                            .measurements
                            .iter()
                            .map(|(version, source)| MeasurementRef {
                                speaker: name.into(),
                                origin: source.origin.clone(),
                                version: version.clone(),
                            })
                            .collect(),
                        sort_value: match sort {
                            Rank::Recent => row.sort_value(Sort::Recent),
                            Rank::Name => 0.0,
                            Rank::Metric(Metric::Price) => row.sort_value(Sort::Price),
                            Rank::Metric(Metric::Score) => row.sort_value(Sort::Score),
                            Rank::Metric(Metric::ScoreEq) => row.sort_value(Sort::ScoreEq),
                            Rank::Metric(_) => f64::NEG_INFINITY,
                        },
                    }
                })),
                Err(error) => errors.push(error.into()),
            }
        }
        if scope.is_none()
            && rows
                .iter()
                .any(|row| row.kind == ProductGallery::Headphones)
            && !sort.uses_relevance(query.trim())
        {
            let reverse = self.browse.search.reverse;
            rows.sort_by(|left, right| {
                let values = right.sort_value.total_cmp(&left.sort_value);
                if values.is_eq() {
                    let names = left.name.cmp(&right.name);
                    if sort == Rank::Name && reverse {
                        names.reverse()
                    } else {
                        names
                    }
                } else if reverse && left.sort_value.is_finite() && right.sort_value.is_finite() {
                    values.reverse()
                } else {
                    values
                }
            });
        }
        (rows, errors)
    }

    fn open_browse_result(&mut self, kind: ProductGallery, name: String, cx: &mut Context<Self>) {
        match kind {
            ProductGallery::Speakers => self.open_speaker(name, cx),
            ProductGallery::Headphones => self.open_headphone(name, cx),
        }
    }

    fn open_browse_measurement(
        &mut self,
        kind: ProductGallery,
        measurement: MeasurementRef,
        cx: &mut Context<Self>,
    ) {
        match kind {
            ProductGallery::Speakers => {
                self.speaker_back = Page::Browse;
                self.show_catalog_variant(measurement, None, cx);
            }
            ProductGallery::Headphones => {
                self.open_headphone_measurement(measurement.speaker, measurement.version, cx);
            }
        }
    }

    pub(super) fn show_catalog_kind(
        &mut self,
        kind: Option<ProductGallery>,
        cx: &mut Context<Self>,
    ) {
        if self.browse.kind != kind {
            self.browse.kind = kind;
            self.browse.reset_scroll();
        }
        self.browse.panel = None;
        self.page = Page::Browse;
        cx.notify();
    }

    pub(super) fn product_pictures(&mut self, target: ProductGallery) -> &mut ProductPictures {
        match target {
            ProductGallery::Speakers => &mut self.browse.pictures,
            ProductGallery::Headphones => &mut self.headphones.pictures,
        }
    }

    pub(super) fn retry_product_pictures(&mut self, cx: &mut Context<Self>) {
        for target in [ProductGallery::Speakers, ProductGallery::Headphones] {
            Rc::make_mut(&mut self.product_pictures(target).loaded)
                .retain(|_, picture| !matches!(picture, ProductPicture::Unavailable));
        }
        cx.notify();
    }

    fn product_gallery_active(&self, target: ProductGallery) -> bool {
        match target {
            ProductGallery::Speakers => self.page == Page::Browse,
            ProductGallery::Headphones => matches!(self.page, Page::Browse | Page::HeadphoneBrowse),
        }
    }

    pub(super) fn update_product_visibility(
        &mut self,
        target: ProductGallery,
        names: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if !self.product_gallery_active(target) {
            return;
        }
        let cache = self.product_pictures(target);
        if cache.visible != names {
            // A 512 × 512 BGRA thumbnail occupies at most 1 MiB before GPU upload.
            remember_departed(&mut cache.recent, &cache.visible, &names, 32);
            cache.visible = names;
            Rc::make_mut(&mut cache.loaded).retain(|name, picture| {
                if matches!(picture, ProductPicture::Loading)
                    || cache.visible.contains(name)
                    || cache.recent.contains(name)
                {
                    return true;
                }
                if let ProductPicture::Ready { image, .. } = picture {
                    cx.drop_image(image.clone(), None);
                }
                false
            });
        }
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
                async move {
                    assets
                        .load(url, decode_product_thumbnail)
                        .await
                        .map(|picture| picture.value)
                },
                cx,
            );
            cx.spawn(async move |app: WeakEntity<Self>, cx| {
                let picture = task.await.unwrap_or(ProductPicture::Unavailable);
                let _ = app.update(cx, |app, cx| {
                    app.product_pictures(target).in_flight -= 1;
                    let visible = app.product_pictures(target).visible.contains(&name);
                    let recent = app.product_pictures(target).recent.contains(&name);
                    let store = Rc::make_mut(&mut app.product_pictures(target).loaded);
                    if visible || recent {
                        store.insert(name, picture);
                        if visible {
                            cx.notify();
                        }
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

    pub(super) fn list_header(
        &mut self,
        list: SpeakerList,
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
        let ranking = list == SpeakerList::Ranking;
        let headphones = !ranking && self.browse.kind == Some(ProductGallery::Headphones);
        let search = div()
            .relative()
            .min_w_0()
            .overflow_hidden()
            .flex_1()
            .child(with_software_keyboard_search(
                SearchBar::new(if ranking {
                    "ranking-search"
                } else {
                    "browse-search"
                })
                .value(list.state(self).query.clone())
                .aria_label(if ranking {
                    "Search speaker ranking"
                } else {
                    "Search the catalog"
                })
                .placeholder(self.tr(if super::use_phone_display(self.content_width) {
                    crate::strings::Text::Search
                } else {
                    crate::strings::Text::SearchByBrandOrModel
                }))
                .show_icon(false)
                .on_change(move |value, _, cx| {
                    let _ = search_app.update(cx, |app, cx| {
                        let state = list.state_mut(app);
                        state.query = value.to_owned();
                        state.reset_scroll();
                        cx.notify();
                    });
                })
                .on_submit(move |value, _, cx| {
                    let _ = submit_app.update(cx, |app, cx| {
                        if ranking {
                            return;
                        }
                        let (matches, _) = app.browse_rows(value);
                        if let [row] = matches.as_slice() {
                            app.open_browse_result(row.kind, row.name.clone(), cx);
                        }
                    });
                }),
            ))
            .when(
                list.state(self).query.is_empty() && self.content_width >= 640.,
                |el| {
                    el.child(
                        div()
                            .absolute()
                            .right_3()
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                WebsiteIcon::Search
                                    .element(px(18.))
                                    .text_color(theme.border_hover),
                            ),
                    )
                },
            );
        let actions = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .when(have_catalog, |el| {
                el.child(
                    div()
                        .id("browse-filters-area")
                        .debug_selector(move || {
                            if ranking {
                                "ranking-filters"
                            } else {
                                "browse-filters"
                            }
                            .into()
                        })
                        .child(
                            IconButton::with_child(
                                "browse-filter-menu",
                                div()
                                    .relative()
                                    .child(
                                        WebsiteIcon::Sliders
                                            .element(px(18.0))
                                            .text_color(theme.text_primary),
                                    )
                                    .when(filter_count > 0, |icon| {
                                        icon.child(
                                            div().absolute().top(px(-8.0)).right(px(-9.0)).child(
                                                Badge::new(filter_count.to_string())
                                                    .size(BadgeSize::Sm)
                                                    .variant(BadgeVariant::Primary)
                                                    .rounded(true),
                                            ),
                                        )
                                    }),
                            )
                            .aria_label(filter_label)
                            .variant(IconButtonVariant::Outline)
                            .size(IconButtonSize::Lg)
                            .selected(panel == Some(BrowsePanel::Filters) || filter_count > 0)
                            .on_click(move |window, cx| {
                                let _ = filter_app.update(cx, |app, cx| {
                                    dismiss_text_input(window, cx);
                                    app.close_analysis_select();
                                    if headphones {
                                        list.state_mut(app).panel = None;
                                        app.open_headphone_filters(HeadphoneList::Browse);
                                    } else if app.content_width < 900.0 {
                                        list.state_mut(app).panel = None;
                                        app.page = Page::SpeakerFilters(list);
                                    } else if list.state_mut(app).panel
                                        == Some(BrowsePanel::Filters)
                                    {
                                        app.discard_filter_drafts();
                                    } else {
                                        list.state_mut(app).panel = Some(BrowsePanel::Filters);
                                    }
                                    cx.notify();
                                });
                            }),
                        ),
                )
                .child(
                    div()
                        .id("browse-sort-area")
                        .debug_selector(move || {
                            if ranking {
                                "ranking-sort-menu"
                            } else {
                                "browse-sort-menu"
                            }
                            .into()
                        })
                        .child(
                            IconButton::with_child(
                                "browse-sort-menu",
                                WebsiteIcon::Sort
                                    .element(px(18.0))
                                    .text_color(theme.text_primary),
                            )
                            .aria_label("Sort")
                            .variant(IconButtonVariant::Outline)
                            .size(IconButtonSize::Lg)
                            .selected(panel == Some(BrowsePanel::Sort))
                            .on_click(move |_window, cx| {
                                let _ = sort_app.update(cx, |app, cx| {
                                    app.close_analysis_select();
                                    list.state_mut(app).filter_draft = None;
                                    list.state_mut(app).panel = (list.state_mut(app).panel
                                        != Some(BrowsePanel::Sort))
                                    .then_some(BrowsePanel::Sort);
                                    cx.notify();
                                });
                            }),
                        ),
                )
            })
            .when(!self.uses_mobile_palette(), |el| {
                el.child(self.command_search_button_sized(true, cx))
            });
        let design = cx.design();
        div()
            .id("browse-header")
            .debug_selector(move || {
                if ranking {
                    "ranking-header"
                } else {
                    "browse-header"
                }
                .into()
            })
            .role(Role::Navigation)
            .aria_label(if ranking {
                "Speaker ranking toolbar"
            } else {
                "Catalogue toolbar"
            })
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .flex_none()
            .h(px(TOOLBAR_HEIGHT))
            .px(px(design.spacing.card_padding))
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .when(!self.desktop_rail_visible, |el| {
                el.child(self.menu_button(cx))
            })
            .when(ranking, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Ranking"),
                )
            })
            .when(
                !ranking && !self.desktop_rail_visible && self.content_width >= 640.,
                |el| {
                    el.child(
                        div()
                            .flex_none()
                            .mx_1()
                            .text_2xl()
                            .text_color(theme.accent)
                            .child(StyledText::new("SPINorama").with_highlights([(
                                0..4,
                                HighlightStyle {
                                    font_weight: Some(FontWeight::BOLD),
                                    ..Default::default()
                                },
                            )])),
                    )
                },
            )
            .child(search)
            .child(actions)
    }

    pub(super) fn list_menu_overlay(&self, card: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let padding = cx.design().spacing.card_padding;
        let backdrop_app = cx.entity().downgrade();
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("browse-panel-backdrop")
                    .debug_selector(|| "browse-panel-backdrop".into())
                    .absolute()
                    .inset_0()
                    .bg(cx.theme().overlay_bg)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = backdrop_app.update(cx, |app, cx| {
                            app.discard_filter_drafts();
                            app.close_analysis_select();
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(TOOLBAR_HEIGHT + 4.0))
                    .right(px(padding))
                    .w(px(self.content_width.min(600.)))
                    .child(card),
            )
    }

    fn catalogue_results(&mut self) -> BrowseResults {
        let query = BrowseQuery {
            text: self.browse.query.clone(),
            kind: self.browse.kind,
            speakers: self.browse.search.clone(),
            headphones: self.headphones.browse.filters.clone(),
        };
        if let Some(cached) = &self.browse.cached_rows
            && cached.query == query
        {
            return cached.results.clone();
        }
        let (rows, errors) = self.browse_rows(&query.text);
        let max_details_height = rows
            .iter()
            .map(BrowseRow::card_details_height)
            .fold(0.0, f32::max);
        let results = BrowseResults {
            rows: rows.into(),
            max_details_height,
            errors,
        };
        self.browse.cached_rows = Some(CachedBrowseRows {
            query,
            results: results.clone(),
        });
        results
    }

    pub(super) fn render_browse(&mut self, _window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let BrowseResults {
            rows,
            max_details_height,
            errors,
        } = self.catalogue_results();
        let count = rows.len();
        let have_catalog = self.browse_catalog().is_some();
        let headphone_only = self.browse.kind == Some(ProductGallery::Headphones);
        let filter_count = if headphone_only {
            self.headphones.browse.active_filters()
        } else {
            self.browse.search.active_filters()
        };
        let has_controls = if headphone_only {
            self.headphones.catalog.is_some()
        } else {
            have_catalog
        };
        let state = if self.catalog_load == LoadState::Idle
            || (self.catalog.is_none() && self.speakers_load_state == LoadState::Loaded)
        {
            &self.speakers_load_state
        } else {
            &self.catalog_load
        };
        let show_speakers = self.browse.kind != Some(ProductGallery::Headphones);
        let show_headphones = self.browse.kind != Some(ProductGallery::Speakers);
        let loading = (show_speakers && *state == LoadState::Loading)
            || (show_headphones && self.headphones.load == LoadState::Loading);
        let retry = self.online_requests
            && !self.catalog_refreshing
            && ((show_speakers && matches!(state, LoadState::Error(_)))
                || (show_headphones && matches!(self.headphones.load, LoadState::Error(_))));
        let status = if show_speakers
            && self.catalog.is_none()
            && self.catalog_preview.is_some()
            && count > 0
        {
            format!("{count} initial results")
        } else if count == 0 && loading {
            "Loading products…".into()
        } else if count == 0 {
            "No products match your search.".into()
        } else if count == 1 {
            "1 product".into()
        } else {
            format!("{count} products")
        };
        let mut errors = errors;
        if show_speakers && let LoadState::Error(error) = state {
            errors.push(format!("Could not load speakers. {error}"));
        }
        if show_headphones && let LoadState::Error(error) = &self.headphones.load {
            errors.push(format!("Could not load headphones. {error}"));
        }

        #[cfg(any(target_os = "android", target_os = "ios"))]
        self.report_browse_startup_frame(_window, count);

        // Website-style header menus: pop-down card on wide
        // screens, full-width panel under the header on narrow ones.
        let panel = self.browse.panel;
        let wide = self.content_width >= 900.0;
        if !wide && panel == Some(BrowsePanel::Filters) {
            self.page = Page::SpeakerFilters(SpeakerList::Browse);
            self.browse.panel = None;
            return self.render_speaker_filters(SpeakerList::Browse, cx);
        }
        let mut overlay_panel = None;
        let mut inline_panel = None;
        if has_controls && let Some(panel) = panel {
            if wide {
                overlay_panel = Some(self.list_panel_card(
                    SpeakerList::Browse,
                    panel,
                    Some((self.content_height - 140.0).max(240.0)),
                    cx,
                ));
            } else {
                inline_panel = Some(self.list_panel_card(SpeakerList::Browse, panel, None, cx));
            }
        }
        let catalog_error = !errors.is_empty();

        let show_inline_switches = !super::use_phone_display(self.content_width);
        let layout_bar = show_inline_switches.then(|| {
            self.section_switcher(
                "browse-inline-layout",
                "Catalogue layout",
                [
                    (true, "browse-grid", "Grid"),
                    (false, "browse-list", "List"),
                ],
                self.browse.grid,
                cx,
                |app, grid, _, _| {
                    if app.browse.grid != grid {
                        app.browse.grid = grid;
                        app.browse.reset_scroll();
                    }
                },
            )
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.list_header(SpeakerList::Browse, filter_count, has_controls, panel, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p(px(design.spacing.card_padding))
                    .gap(px(design.spacing.control_gap))
                    .when(
                        show_inline_switches || count > 0 || crate::api::dev_site().is_some(),
                        |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .when(show_inline_switches, |row| {
                                        row.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap_2()
                                                .children(layout_bar),
                                        )
                                    })
                                    .when(count > 0 || crate::api::dev_site().is_some(), |row| {
                                        row.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap_2()
                                                .items_center()
                                                .children(self.catalog_source(cx))
                                                .when(count > 0, |status_row| {
                                                    status_row.child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(theme.text_secondary)
                                                            .child(status.clone()),
                                                    )
                                                }),
                                        )
                                    }),
                            )
                        },
                    )
                    .when_some(self.browse.return_measurement.clone(), |el, measurement| {
                        let label = format!("Back to {}", measurement.speaker);
                        el.child(
                            div().flex().child(Self::plot_control_action(
                                "catalog-return-to-measurement",
                                Button::new("catalog-return-to-measurement", label.clone())
                                    .size(ButtonSize::Sm),
                                label,
                                cx,
                                move |app, _, cx| {
                                    app.browse.return_measurement = None;
                                    app.show_catalog_variant(measurement.clone(), None, cx);
                                    app.select_product_section(false, Section::Details, cx);
                                },
                            )),
                        )
                    })
                    .children(errors.into_iter().map(|error| {
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(error)
                    }))
                    .children(inline_panel)
                    .when(loading || retry, |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_color(theme.text_secondary)
                                .when(loading, |el| el.child(Spinner::new().size(SpinnerSize::Sm)))
                                .when(count == 0 && loading, |el| el.child(status))
                                .when(retry, |el| {
                                    el.child(Self::catalog_refresh_button(
                                        "browse-retry",
                                        "Retry",
                                        cx,
                                    ))
                                }),
                        )
                    })
                    .when(count == 0 && !loading && !retry && !catalog_error, |el| {
                        el.child(
                            EmptyState::new("No matching products")
                                .description("Try another brand or model, or adjust your filters."),
                        )
                    })
                    .when(have_catalog, |el| {
                        el.children(self.catalog_notice(
                            self.catalog_freshness,
                            "speaker catalog",
                            cx,
                        ))
                    })
                    .when(count > 0, |el| {
                        let app = cx.entity().downgrade();
                        let grid = self.browse.grid;
                        let available = self.content_width;
                        let columns = if grid {
                            // Scale columns up to wide/ultrawide displays while keeping balanced margins.
                            let gutters = (available - 768.).clamp(0., 96.);
                            let inner = (available - gutters).min(2160.);
                            ((inner + 16.) / (CATALOG_CARD_WIDTH + 16.)).floor().max(1.) as usize
                        } else {
                            1
                        };
                        let width = if grid {
                            available.min(CATALOG_CARD_WIDTH)
                        } else {
                            available
                        };
                        let gap = if grid && columns > 1 {
                            ((available - columns as f32 * width) / (columns + 1) as f32)
                                .clamp(8., 56.)
                        } else {
                            0.
                        };
                        let inset =
                            (available - width * columns as f32 - gap * (columns - 1) as f32) * 0.5;
                        let row_gap = if grid { 16. } else { 0. };
                        let row_height = if grid {
                            width * CATALOG_PORTRAIT_RATIO + max_details_height + row_gap
                        } else {
                            88.0
                        };
                        let visible = VisibleCatalogCards {
                            app: app.clone(),
                            rows: rows.clone(),
                            columns,
                        };
                        let speakers = self.browse.pictures.loaded.clone();
                        let headphones = self.headphones.pictures.loaded.clone();
                        el.child(
                            uniform_list(
                                "browse-results",
                                rows.len().div_ceil(columns),
                                move |range, window, cx| {
                                    range
                                        .map(|index| {
                                            let start = index * columns;
                                            div()
                                                .h(px(row_height))
                                                .flex()
                                                .gap(px(gap))
                                                .pl(px(inset))
                                                .pb(px(row_gap))
                                                .children(
                                                    (start..(start + columns).min(rows.len())).map(
                                                        |index| {
                                                            let row = &rows[index];
                                                            let pictures = match row.kind {
                                                                ProductGallery::Speakers => {
                                                                    &speakers
                                                                }
                                                                ProductGallery::Headphones => {
                                                                    &headphones
                                                                }
                                                            };
                                                            catalog_card(
                                                                row,
                                                                index,
                                                                pictures.get(&row.name),
                                                                (grid, width),
                                                                &app,
                                                                window,
                                                                cx,
                                                            )
                                                        },
                                                    ),
                                                )
                                        })
                                        .collect()
                                },
                            )
                            .track_scroll(&self.browse.scroll)
                            .with_decoration(visible)
                            .flex_1()
                            .min_h_0(),
                        )
                    }),
            )
            .children(overlay_panel.map(|card| self.list_menu_overlay(card, cx)))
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
                Page::GraphGallery => "Gallery",
                Page::HeadphoneRanking | Page::Ranking => "Ranking",
                Page::RankingMeasurements => "Measurements",
                Page::Settings => "Settings",
                Page::Saved => "Saved",
                Page::LocalMeasurement => "Measurement",
                Page::Similar => "Similar",
                Page::SpeakerInfo => self.tr(crate::strings::Text::Details),
                Page::Statistics => "Statistics",
                _ => "Back",
            };
            (label, target)
        };
        match page {
            Page::Speaker if self.gallery_return => ("Gallery", Page::GraphGallery),
            Page::GraphGallery => named(self.speaker_back),
            Page::SpeakerInfo => ("Gallery", Page::GraphGallery),
            Page::SpeakerFilters(list) => match list {
                SpeakerList::Browse => (self.tr(crate::strings::Text::Browse), Page::Browse),
                SpeakerList::Ranking => ("Ranking", Page::Ranking),
                SpeakerList::Equalizer => ("Presets", Page::EqLibrary),
            },
            Page::RankingMeasurements => named(self.analysis.ranking_measurements_back),
            Page::EqLibrary | Page::HeadphoneBrowse | Page::HeadphoneRanking => {
                ("Explore", Page::Explore)
            }
            Page::Ranking => named(self.analysis.ranking_back),
            Page::Statistics => named(self.analysis.statistics_back),
            Page::EqPreset => match self.eq.back {
                Some(
                    target @ (Page::Speaker
                    | Page::GraphGallery
                    | Page::SpeakerInfo
                    | Page::HeadphoneDetail
                    | Page::LocalMeasurement
                    | Page::Saved),
                ) => named(target),
                _ => ("Presets", Page::EqLibrary),
            },
            Page::HeadphoneDetail => named(self.headphones.back),
            Page::LocalMeasurement => ("Saved", Page::Saved),
            Page::RoomFit => named(self.room_fit_origin()),
            Page::HeadphoneFilters(list) => match list {
                HeadphoneList::Browse => named(self.headphones.filters_back),
                HeadphoneList::Ranking => ("Ranking", Page::HeadphoneRanking),
                HeadphoneList::Equalizer => ("Presets", Page::EqLibrary),
            },
            Page::Help => ("Back", self.links.help_back),
            Page::OpenLink => ("Back", self.links.back),
            Page::Speaker => named(self.speaker_back),
            Page::Compare => named(self.compare.back()),
            Page::Similar => named(self.similar.back),
            Page::Browse | Page::Explore | Page::Saved | Page::Settings => {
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
            Page::Browse | Page::HeadphoneBrowse | Page::Explore | Page::Saved => return None,
            Page::Settings
                if super::use_phone_display(self.content_width)
                    && self.settings.category.is_some() =>
            {
                ("Settings", Page::Settings)
            }
            Page::Speaker if self.contour_values_open() => ("Plot", Page::Speaker),
            Page::Speaker if self.subplot_expanded => ("Overview", Page::Speaker),
            page @ (Page::Speaker | Page::HeadphoneDetail) if self.product_chart_expanded => {
                ("Collapse", page)
            }
            Page::Compare if self.compare.saved_panel => ("Chart", Page::Compare),
            Page::Similar if self.similar_preview_focused() => ("Matches", Page::Similar),
            Page::Compare if self.compare.expanded => ("Compare", Page::Compare),
            Page::Statistics if self.analysis.statistics_draft_open() => {
                ("Statistics", Page::Statistics)
            }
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

    pub(super) fn list_panel_open(&self) -> bool {
        match self.page {
            Page::Ranking => self.analysis.ranking.panel.is_some(),
            Page::Browse => self.browse.panel.is_some(),
            _ => false,
        }
    }

    pub(super) fn discard_filter_drafts(&mut self) {
        match self.page {
            Page::Ranking => {
                self.analysis.ranking.panel = None;
                self.analysis.ranking.filter_draft = None;
            }
            Page::Browse => {
                self.browse.panel = None;
                self.browse.filter_draft = None;
            }
            Page::SpeakerFilters(list) => list.state_mut(self).filter_draft = None,
            Page::HeadphoneFilters(_) => self.headphones.filter_draft = None,
            _ => {}
        }
    }

    pub(super) fn navigate_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list_panel_open() {
            dismiss_text_input(window, cx);
            self.close_analysis_select();
            self.discard_filter_drafts();
            return;
        }
        let Some((_, target)) = self.back_destination() else {
            return;
        };
        self.discard_filter_drafts();
        dismiss_text_input(window, cx);
        self.close_analysis_select();
        self.close_comparison_picker();
        match self.page {
            Page::Compare if self.compare.saved_panel => {
                self.compare.saved_panel = false;
                self.compare.saved.name = None;
            }
            Page::Compare if self.compare.expanded => self.set_comparison_expanded(false),
            Page::Statistics if self.analysis.statistics_draft_open() => {
                self.analysis.cancel_statistics_draft()
            }
            Page::Statistics if self.analysis.statistics_members_open() => {
                self.analysis.close_statistics_members();
            }
            Page::Statistics if self.analysis.statistics_results_open() => {
                self.analysis.close_statistics_results();
            }
            Page::Statistics if self.analysis.statistics_expanded => {
                self.analysis.close_statistics_view();
            }
            Page::Settings if target == Page::Settings => {
                self.settings.category = None;
                self.settings.notice = None;
            }
            Page::LocalMeasurement => {
                self.local_measurement = Default::default();
                self.saved_category = SavedCategory::Measurements;
            }
            Page::Similar if target == Page::Similar => self.similar.clear_preview(),
            Page::OpenLink => self.links.status = None,
            Page::Speaker if self.contour_values_open() => self.close_contour_values(),
            Page::Speaker if self.subplot_expanded => self.subplot_expanded = false,
            Page::Speaker | Page::HeadphoneDetail if self.product_chart_expanded => {
                self.product_chart_expanded = false
            }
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
        self.analysis.picker_open()
            || self.display_open
            || self.graph_dropdown_open
            || self.picture_viewer.is_some()
            || self.expanded_eq_graph.is_some()
            || self.graph_search.is_some()
            || self.root_menu_open
            || self.palette_open
            || self.measurement_query.is_some()
            || self.list_panel_open()
            || self.back_destination().is_some()
    }

    /// Closes a view in response to Android Back.
    #[cfg(any(test, target_os = "android"))]
    pub fn system_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.analysis.picker_open() {
            self.close_analysis_select();
            cx.notify();
            return;
        }
        if self.display_open {
            self.close_display_panel();
            cx.notify();
            return;
        }
        if self.graph_dropdown_open {
            self.graph_dropdown_open = false;
            cx.notify();
            return;
        }
        if self.palette_open {
            self.close_command_palette(window, cx);
            return;
        }
        if self.root_menu_open {
            self.close_root_menu(window, cx);
            return;
        }
        if self.graph_search.is_some() {
            self.close_graph_search(window, cx);
            return;
        }
        if self.picture_viewer.is_some() {
            self.close_picture_viewer(window, cx);
            return;
        }
        if self.expanded_eq_graph.is_some() {
            self.close_expanded_eq_graph(window, cx);
            return;
        }
        if self.measurement_query.is_some() {
            self.close_measurement_picker(window, cx);
            return;
        }
        if matches!(self.page, Page::Compare | Page::Similar) && self.close_comparison_picker() {
            dismiss_text_input(window, cx);
            cx.notify();
            return;
        }
        self.navigate_back(window, cx);
        cx.notify();
    }

    fn product_path_section(&self) -> Option<Section> {
        match self.page {
            Page::Speaker if self.is_native_speaker_detail() => Some(self.speaker_section),
            Page::SpeakerInfo => Some(Section::Details),
            Page::HeadphoneDetail => Some(self.headphone_section),
            _ => None,
        }
    }

    fn product_path(&self, section: Section, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::strings::Text;
        let theme = cx.theme();
        let headphones = self.page == Page::HeadphoneDetail;
        let (kind, name) = if headphones {
            (ProductGallery::Headphones, self.headphones.selected_name())
        } else {
            (ProductGallery::Speakers, self.selected_speaker.clone())
        };
        let category = if headphones {
            self.tr(Text::Headphones)
        } else {
            self.tr(Text::Speakers)
        };
        let name = name.unwrap_or_else(|| category.to_owned());
        let catalogue = self.tr(BROWSE.text);
        let categories = [
            (
                CrumbTarget::Catalog(ProductGallery::Speakers),
                self.tr(Text::Speakers).to_owned(),
            ),
            (
                CrumbTarget::Catalog(ProductGallery::Headphones),
                self.tr(Text::Headphones).to_owned(),
            ),
        ];
        // On phones the path has its own line. Elsewhere reserve room for Back
        // and the trailing actions before choosing which segments to collapse.
        let width = if self.breadcrumb_height() > 0.0 {
            self.content_width
        } else {
            let actions = if section == Section::Graphs {
                390.0
            } else {
                185.0
            };
            (self.content_width - actions).max(180.0)
        };
        let compact = width < 505.0
            || (width < 550.0 && self.graph_options.text_size == crate::types::PlotTextSize::Large);
        let separator = || {
            div()
                .flex_none()
                .text_sm()
                .text_color(theme.text_muted)
                .child("›")
        };
        let mut path = div()
            .id("breadcrumbs")
            .debug_selector(|| "breadcrumbs".into())
            .role(Role::Navigation)
            .aria_label("Product navigation")
            .aria_description(format!("{catalogue} › {category} › {name}"))
            .flex()
            .items_center()
            .gap_1()
            .min_w_0();
        if width < 675.0 {
            let current = CrumbTarget::Product(headphones);
            let locations = [(CrumbTarget::Home, catalogue.to_owned())]
                .into_iter()
                .chain(categories)
                .chain([(current, name)])
                .collect();
            path = path.child(
                self.choice_picker(
                    "breadcrumb-location",
                    None,
                    Some(current),
                    locations,
                    cx,
                    Self::open_crumb,
                )
                .aria_label("Product location")
                .size(SelectSize::Sm)
                .width(if compact { width * 0.34 } else { 148.0 }),
            );
        } else {
            path = path
                .child(Self::plot_control_action(
                    "breadcrumb-catalogue",
                    Button::new("breadcrumb-catalogue-button", catalogue)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm),
                    catalogue,
                    cx,
                    |app, window, cx| app.open_crumb(CrumbTarget::Home, window, cx),
                ))
                .child(separator())
                .child(
                    self.choice_picker(
                        "product-category",
                        None,
                        Some(CrumbTarget::Catalog(kind)),
                        categories.into(),
                        cx,
                        Self::open_crumb,
                    )
                    .aria_label("Catalogue category")
                    .size(SelectSize::Sm)
                    .width(100.0),
                )
                .child(separator())
                .child(
                    div()
                        .id("breadcrumb-product")
                        .debug_selector(|| "breadcrumb-product".into())
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(name.clone())
                        .min_w_0()
                        .max_w(px(300.0))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                );
        }
        path.child(separator())
            .child(self.product_measurement_picker(
                headphones,
                if compact { width * 0.33 } else { 150.0 },
                cx,
            ))
            .child(separator())
            .child(self.product_sections(headphones, section, compact.then_some(width * 0.25), cx))
    }

    fn render_breadcrumbs(&self, title: String, cx: &mut Context<Self>) -> Stateful<Div> {
        if let Some(section) = self.product_path_section() {
            return self.product_path(section, cx);
        }
        if self.page == Page::Compare {
            let icon = WebsiteIcon::Home
                .element(px(18.0))
                .text_color(cx.theme().text_secondary);
            let mut path = div()
                .id("breadcrumbs")
                .debug_selector(|| "breadcrumbs".into())
                .role(Role::Navigation)
                .aria_label("Breadcrumbs")
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .w_full()
                .overflow_hidden()
                .child(Self::plot_control_action(
                    "breadcrumb-home",
                    Button::new("compare-home", "")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .custom_icon_left(icon),
                    "Home",
                    cx,
                    |app, window, cx| app.open_crumb(CrumbTarget::Home, window, cx),
                ))
                .child("›");
            if self.compare.saved_panel || self.compare.expanded {
                path = path
                    .child(Self::plot_control_action(
                        "breadcrumb-compare",
                        Button::new("compare-root", "Compare")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm),
                        "Compare",
                        cx,
                        |app, _, cx| {
                            app.compare.saved_panel = false;
                            app.set_comparison_expanded(false);
                            cx.notify();
                        },
                    ))
                    .child("›");
            }
            return path.child(div().min_w_0().truncate().text_sm().child(title));
        }
        let root = match self.page {
            Page::Statistics | Page::Similar | Page::RoomFit | Page::EqLibrary | Page::EqPreset => {
                (
                    self.tr(EXPLORE.text),
                    CrumbTarget::Page(Page::Explore),
                    "explore",
                )
            }
            Page::LocalMeasurement => {
                (self.tr(SAVED.text), CrumbTarget::Page(Page::Saved), "saved")
            }
            Page::Settings => (self.tr(SETTINGS.text), CrumbTarget::Settings, "settings"),
            _ => (self.tr(BROWSE.text), CrumbTarget::Home, "catalogue"),
        };
        let mut crumbs = vec![(root.0.to_owned(), root.1, root.2)];
        match self.page {
            Page::Browse => {
                if let Some(kind) = self.browse.kind {
                    let label = match kind {
                        ProductGallery::Speakers => "Speakers",
                        ProductGallery::Headphones => "Headphones",
                    };
                    crumbs.push((
                        label.into(),
                        CrumbTarget::Catalog(kind),
                        "breadcrumb-category",
                    ));
                }
            }
            Page::Speaker | Page::GraphGallery => {
                crumbs.push((
                    self.tr(crate::strings::Text::Speakers).into(),
                    CrumbTarget::Catalog(ProductGallery::Speakers),
                    "breadcrumb-category",
                ));
                if let Some(product) = self.selected_speaker.clone() {
                    crumbs.push((product, CrumbTarget::Product(false), "breadcrumb-product"));
                }
                if self.page == Page::GraphGallery {
                    crumbs.push((title, CrumbTarget::Page(self.page), "breadcrumb-current"));
                }
            }
            Page::Statistics => {
                crumbs.push((
                    "Statistics".into(),
                    CrumbTarget::Statistics,
                    "breadcrumb-statistics",
                ));
                crumbs.push((
                    self.analysis.breadcrumb_view().into(),
                    CrumbTarget::Analysis,
                    "breadcrumb-statistics-view",
                ));
                if let Some(panel) = self.analysis.breadcrumb_panel() {
                    crumbs.push((
                        panel.into(),
                        CrumbTarget::Page(Page::Statistics),
                        "statistics-panel",
                    ));
                }
            }
            Page::Saved | Page::Explore => {
                crumbs[0] = (title, CrumbTarget::Page(self.page), "current");
            }
            Page::Settings
                if self.settings.category.is_none()
                    || !super::use_phone_display(self.content_width) => {}
            _ if !title.is_empty() => {
                crumbs.push((title, CrumbTarget::Page(self.page), "breadcrumb-current"))
            }
            _ => {}
        }

        let current = crumbs.last().expect("every path has a root");
        let compact = super::use_phone_display(self.content_width);
        let bar = div()
            .id("breadcrumbs")
            .debug_selector(|| "breadcrumbs".into())
            .role(Role::Navigation)
            .aria_label("Breadcrumbs")
            .aria_description(
                crumbs
                    .iter()
                    .map(|(label, _, _)| label.as_str())
                    .collect::<Vec<_>>()
                    .join(" › "),
            )
            .flex()
            .items_center()
            .gap_2()
            .min_w_0();
        if crumbs.len() == 1 {
            return bar.child(
                div()
                    .id("page-heading")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(current.0.clone())
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(current.0.clone()),
            );
        }

        // The toolkit trail supports pointer jumps. The location selector also exposes
        // every destination to keyboard and accessibility users, and fits compact screens.
        let mut choices: Vec<_> = crumbs
            .iter()
            .map(|(label, target, _)| (*target, label.clone()))
            .collect();
        if compact
            && let [.., (product, CrumbTarget::Product(_), _), (leaf, _, _)] = crumbs.as_slice()
            && let Some((_, label)) = choices.last_mut()
        {
            *label = format!("{product} › {leaf}");
        }
        let picker = self
            .choice_picker(
                "breadcrumb-location",
                None,
                compact.then_some(current.1),
                choices,
                cx,
                Self::open_crumb,
            )
            .aria_label(if compact {
                "Navigate path".to_owned()
            } else {
                format!("Navigate path, current location {}", current.0)
            })
            .size(SelectSize::Sm);
        if compact {
            return bar
                .overflow_hidden()
                .child(if self.breadcrumb_height() > 0.0 {
                    picker.width(self.content_width.min(240.0))
                } else {
                    picker
                });
        }
        let items = crumbs
            .iter()
            .map(|(label, _, id)| BreadcrumbItem::new(*id, label.clone()))
            .collect();
        let app = cx.entity().downgrade();
        bar.child(
            div()
                .id("breadcrumb-trail")
                .debug_selector(|| "breadcrumb-trail".into())
                .min_w_0()
                .overflow_x_scroll()
                .child(
                    Breadcrumbs::new()
                        .items(items)
                        .separator(BreadcrumbSeparator::Chevron)
                        .aria_label("Current path")
                        .on_click(move |id, window, cx| {
                            if let Some((_, target, _)) =
                                crumbs.iter().find(|(_, _, key)| *key == id.as_ref())
                            {
                                let _ =
                                    app.update(cx, |app, cx| app.open_crumb(*target, window, cx));
                            }
                        }),
                ),
        )
    }

    fn open_crumb(&mut self, target: CrumbTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.record_history();
        dismiss_text_input(window, cx);
        self.close_analysis_select();
        self.close_display_panel();
        self.graph_dropdown_open = false;
        match target {
            CrumbTarget::Home => self.show_catalog_kind(None, cx),
            CrumbTarget::Catalog(kind) => self.show_catalog_kind(Some(kind), cx),
            CrumbTarget::Product(headphones) => self.select_product_section(
                headphones,
                if headphones {
                    Section::Summary
                } else {
                    Section::Details
                },
                cx,
            ),
            CrumbTarget::Statistics => self.analysis.open_statistics_overview(),
            CrumbTarget::Analysis => self.analysis.open_statistics_chart(),
            CrumbTarget::Settings => self.navigate_back(window, cx),
            CrumbTarget::Page(page) => self.page = page,
        }
        cx.notify();
    }

    pub(super) fn path_separator(cx: &App) -> Div {
        div()
            .flex_none()
            .text_sm()
            .text_color(cx.theme().text_muted)
            .child("›")
    }

    fn context_header(&self, cx: &mut Context<Self>) -> Div {
        let heading = match self.page {
            Page::Compare => "Compare",
            Page::Similar => "Similar",
            Page::HeadphoneDetail => "Headphones",
            _ => "Speaker",
        };
        let row = || div().w_full().flex().items_center().gap_1().min_w_0();
        let theme = cx.theme();
        let mut bar = div()
            .id("breadcrumbs")
            .debug_selector(|| "breadcrumbs".into())
            .role(Role::Navigation)
            .aria_label(format!("{heading} navigation"))
            .w_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(4.0))
            .px_2();
        let path_width = self.context_path_width();
        let is_product = matches!(
            self.page,
            Page::Speaker | Page::GraphGallery | Page::SpeakerInfo | Page::HeadphoneDetail
        );
        let compact_product = is_product && path_width < Self::STACK_MEASUREMENT;
        let trailing_context_menu = self.desktop_rail_visible
            && matches!(
                self.page,
                Page::Speaker
                    | Page::GraphGallery
                    | Page::SpeakerInfo
                    | Page::HeadphoneDetail
                    | Page::Compare
                    | Page::Similar
            );
        let mut first = row()
            .when(!self.desktop_rail_visible, |first| {
                first.child(self.menu_button(cx))
            })
            .when_some(
                self.back_destination()
                    .filter(|(_, target)| self.page != Page::Compare || *target != Page::Browse),
                |first, (label, _)| {
                    first.child(Self::plot_control_action(
                        "navigation-back",
                        Button::new("navigation-back", "←")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm),
                        format!("Back to {label}"),
                        cx,
                        Self::navigate_back,
                    ))
                },
            )
            .when(!compact_product && !self.desktop_rail_visible, |first| {
                first.child(
                    div()
                        .h(px(18.0))
                        .border_l_1()
                        .border_color(theme.border)
                        .mx_1(),
                )
            })
            .when(self.desktop_rail_visible, |first| {
                first
                    .child(Self::plot_control_action(
                        "history-back",
                        Button::new("history-back", "‹")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .disabled(!self.history.can_go_back()),
                        "Go back in history",
                        cx,
                        Self::history_back,
                    ))
                    .child(Self::plot_control_action(
                        "history-forward",
                        Button::new("history-forward", "›")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .disabled(!self.history.can_go_forward()),
                        "Go forward in history",
                        cx,
                        Self::history_forward,
                    ))
            })
            .child(Self::icon_control_action(
                "breadcrumb-home",
                IconButton::with_child(
                    "breadcrumb-home-button",
                    WebsiteIcon::Home
                        .element(px(17.))
                        .text_color(theme.text_secondary),
                )
                .variant(IconButtonVariant::Ghost)
                .size(IconButtonSize::Md),
                "Home",
                cx,
                |app, window, cx| {
                    app.close_comparison_picker();
                    app.open_crumb(CrumbTarget::Home, window, cx);
                },
            ))
            .when(!compact_product, |first| {
                first.child(Self::path_separator(cx)).child(
                    div()
                        .flex_none()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(heading),
                )
            });
        let mut display_button = self
            .display_panel_button_visible()
            .then(|| self.display_panel_button(cx))
            .flatten();
        let mut help_button =
            (self.page == Page::HeadphoneDetail && self.has_context_help()).then(|| {
                Self::plot_control_action(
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
                )
            });
        match self.page {
            Page::Compare => {
                bar = bar.child(first);
            }
            Page::Similar => {
                bar = bar.child(
                    first.child(Self::path_separator(cx)).child(
                        div()
                            .flex_1()
                            .max_w(px(300.))
                            .min_w_0()
                            .child(self.speaker_picker(
                                Picker::Reference,
                                "similar-speaker",
                                "Reference speaker",
                                self.similar.reference.as_deref(),
                                cx,
                            )),
                    ),
                );
            }
            Page::HeadphoneDetail => {
                let name = self
                    .headphones
                    .selected_name()
                    .unwrap_or_else(|| "Headphone".into());
                first = first
                    .when(!compact_product, |el| el.child(Self::path_separator(cx)))
                    .child(
                        div()
                            .id("breadcrumb-product")
                            .debug_selector(|| "breadcrumb-product".into())
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(name.clone())
                            .flex_1()
                            .min_w_0()
                            .max_w(px(280.0))
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(Self::path_separator(cx))
                    .child(self.product_measurement_picker(
                        true,
                        if compact_product {
                            (path_width * 0.34).min(140.0)
                        } else {
                            160.0
                        },
                        cx,
                    ));
                let sections = self.product_sections(true, self.headphone_section, None, cx);
                if path_width < Self::STACK_SECTIONS {
                    let row2 = row()
                        .justify_between()
                        .child(
                            div()
                                .id("headphone-sections-scroll")
                                .min_w_0()
                                .overflow_x_scroll()
                                .child(sections),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap_1()
                                .children(display_button.take())
                                .children(help_button.take()),
                        );
                    bar = bar.child(first).child(row2);
                } else {
                    bar = bar.child(first.child(Self::path_separator(cx)).child(sections));
                }
            }
            _ => {
                let narrow = path_width < Self::STACK_MEASUREMENT;
                first = first
                    .when(!compact_product, |el| el.child(Self::path_separator(cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(if narrow { 110.0 } else { 140.0 }))
                            .max_w(px(280.))
                            .overflow_hidden()
                            .child(self.speaker_picker(
                                Picker::Product,
                                "product-model",
                                "Model",
                                self.selected_speaker.as_deref(),
                                cx,
                            )),
                    );
                let measurement_width = if narrow {
                    path_width.min(440.0)
                } else if path_width < Self::STACK_SECTIONS {
                    ((path_width - 180.0) * 0.60).min(380.0)
                } else {
                    ((path_width - 465.0) * 0.62).min(380.0)
                };
                if narrow {
                    first = first.child(self.product_measurement_picker(
                        false,
                        (path_width * 0.32).min(130.),
                        cx,
                    ));
                } else {
                    first = first
                        .child(Self::path_separator(cx))
                        .child(self.measurement_selects(
                            MeasurementTarget::Product,
                            measurement_width,
                            cx,
                        ));
                }
                let section = if self.page == Page::SpeakerInfo {
                    Section::Details
                } else {
                    self.speaker_section
                };
                let sections = self.product_sections(false, section, None, cx);
                if path_width < Self::STACK_SECTIONS {
                    bar = bar.child(first).child(
                        row()
                            .id("speaker-sections-scroll")
                            .overflow_x_scroll()
                            .child(sections),
                    );
                } else {
                    bar = bar.child(first.child(Self::path_separator(cx)).child(sections));
                }
            }
        }
        div()
            .min_h(px(TOOLBAR_HEIGHT + self.breadcrumb_height()))
            .py_1()
            .flex_none()
            .flex()
            .items_center()
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .child(bar.flex_1().min_w_0())
            .children(display_button.map(|btn| div().flex_none().pr_2().child(btn)))
            .children(help_button.map(|btn| div().flex_none().pr_2().child(btn)))
            .when(trailing_context_menu, |header| {
                header.child(
                    div()
                        .flex_none()
                        .pr_2()
                        .child(self.context_actions_button(cx)),
                )
            })
            .when(self.desktop_search_visible(), |header| {
                header.child(
                    div()
                        .flex_none()
                        .pr_2()
                        .child(self.command_search_button(cx)),
                )
            })
    }

    pub(super) fn render_navigation(&mut self, cx: &mut Context<Self>) -> Div {
        if self.uses_context_header() {
            return self.context_header(cx);
        }
        let theme = cx.theme();
        let design = cx.design();
        let compact_statistics = self.compact_statistics_toolbar();
        let product_graph_visible = match self.page {
            Page::Speaker => self.speaker_section.is_single_graph(),
            Page::HeadphoneDetail => {
                self.headphone_section == super::product_workspace::Section::Graphs
            }
            _ => true,
        };
        let frequency_plot = product_graph_visible && self.supports_frequency_inspection();
        let compact_plot_toolbar = frequency_plot
            && (super::use_phone_display(self.content_width) || !self.desktop_menu_visible);
        let title = match self.page {
            Page::Browse => self.tr(crate::strings::Text::Speakers).into(),
            Page::Saved => self.tr(crate::strings::Text::Saved).into(),
            Page::SpeakerFilters(SpeakerList::Browse) => "Speaker filters".into(),
            Page::SpeakerFilters(SpeakerList::Ranking) => "Ranking filters".into(),
            Page::SpeakerFilters(SpeakerList::Equalizer) => "Speaker EQ filters".into(),
            Page::SpeakerInfo => self.tr(crate::strings::Text::Details).into(),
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
            Page::Statistics if self.analysis.statistics_draft_open() => "Configure chart".into(),
            Page::Statistics if self.analysis.statistics_expanded => {
                self.analysis.statistics_view_title().into()
            }
            Page::Statistics => "Statistics".into(),
            Page::EqLibrary | Page::EqPreset => self.eq.kind.title().into(),
            Page::HeadphoneBrowse => "Headphones".into(),
            Page::HeadphoneRanking => "Headphone ranking".into(),
            Page::HeadphoneFilters(HeadphoneList::Equalizer) => "Headphone EQ filters".into(),
            Page::HeadphoneFilters(_) => "Headphone filters".into(),
            Page::HeadphoneDetail => self
                .headphones
                .selected_name()
                .unwrap_or_else(|| "Headphone".into()),
            Page::Settings if super::use_phone_display(self.content_width) => self
                .settings
                .category
                .map_or("Settings", |category| category.label())
                .into(),
            Page::Settings => "Settings".into(),
            Page::Help => "Help".into(),
            Page::OpenLink => "Open link".into(),
            Page::Speaker => self.selected_speaker.clone().unwrap_or_default(),
        };

        let breadcrumb_height = self.breadcrumb_height();
        let mut breadcrumbs = Some(self.render_breadcrumbs(title, cx));
        let show_leading_menu = !self.desktop_rail_visible
            && (self.desktop_menu_visible
                || self.has_mobile_navigation()
                || (self.uses_mobile_palette()
                    && matches!(
                        self.page,
                        Page::Browse
                            | Page::HeadphoneBrowse
                            | Page::Compare
                            | Page::Explore
                            | Page::Saved
                    )));
        let toolbar = div()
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
            .when(show_leading_menu, |el| el.child(self.menu_button(cx)))
            .when_some(
                self.back_destination()
                    .filter(|(_, target)| self.page != Page::Compare || *target != Page::Browse),
                |el, (label, _)| {
                    let back = if self.product_path_section().is_some()
                        && !super::use_phone_display(self.content_width)
                    {
                        Button::new("navigation-back", "←").size(ButtonSize::Sm)
                    } else if compact_statistics {
                        Button::new("navigation-back", "Back")
                            .size(ButtonSize::Sm)
                            .icon_left("‹")
                    } else if compact_plot_toolbar {
                        Button::new("navigation-back", label)
                            .size(ButtonSize::Sm)
                            .icon_left("‹")
                    } else {
                        Button::new("navigation-back", label).icon_left("‹")
                    };
                    el.child(Self::plot_control_action(
                        "navigation-back",
                        back.variant(ButtonVariant::Ghost),
                        label,
                        cx,
                        Self::navigate_back,
                    ))
                },
            )
            .child(div().id("navigation-title").flex_1().min_w_0().children(
                if breadcrumb_height == 0.0 {
                    breadcrumbs.take()
                } else {
                    None
                },
            ))
            .when(
                matches!(self.page, Page::Speaker | Page::SpeakerInfo),
                |el| el.children(self.speaker_link_button(compact_plot_toolbar, cx)),
            )
            .when(self.desktop_search_visible(), |el| {
                el.child(self.command_search_button(cx))
            })
            .when(product_graph_visible, |el| {
                el.children(self.display_panel_button(cx))
            })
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
            .when(
                self.page == Page::Compare
                    && self.compare.expanded
                    && !self.compare.saved_panel
                    && !self.frequency_values_open()
                    && self.compare.request().is_some(),
                |el| el.child(self.compare_link_button(true, cx)),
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
            .when(
                !self.product_chart_expanded
                    && self.content_height >= 360.0
                    && self.content_width >= 500.0
                    && ((self.is_native_speaker_detail()
                        && self.speaker_section.is_single_graph())
                        || (self.page == Page::HeadphoneDetail
                            && self.headphone_section
                                == super::product_workspace::Section::Graphs))
                    && !self.frequency_values_open()
                    && !self.contour_values_open(),
                |el| el.child(self.product_expand_button(cx)),
            )
            .when(frequency_plot, |el| {
                el.child(Self::plot_control(
                    "zoom-out-frequency",
                    Button::new("zoom-out-frequency", "−")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm),
                    "Zoom out on frequency",
                    cx,
                    |app| app.zoom_frequency(0.5, 0.5),
                ))
                .child(Self::plot_control(
                    "zoom-frequency",
                    Button::new("zoom-frequency", "+")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm),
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
                    .size(ButtonSize::Sm),
                    "Reset plot view",
                    cx,
                    Self::reset_plot_view,
                ))
            });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(breadcrumbs.map(|bar| {
                div()
                    .min_h(px(breadcrumb_height))
                    .py_1()
                    .px_2()
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .child(bar)
            }))
    }

    pub(super) fn reset_plot_view(&mut self) {
        self.frequency_inspection.reset_view();
        self.contour_inspection.clear_point();
        self.freq_spl_zoom.reset();
    }
}

fn decode_product_thumbnail(bytes: &[u8]) -> Result<ProductPicture, String> {
    // Published product photos are 400 × 600; keep them at full native resolution
    // (avoiding downscale-then-upscale blur on Retina displays) and only downscale
    // oversized manufacturer photos with a sharp Lanczos3 filter.
    const MAX_PRODUCT_THUMBNAIL_PIXELS: u32 = 1024;
    let image = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    let mut rgba = if image.width().max(image.height()) > MAX_PRODUCT_THUMBNAIL_PIXELS {
        image
            .resize(
                MAX_PRODUCT_THUMBNAIL_PIXELS,
                MAX_PRODUCT_THUMBNAIL_PIXELS,
                image::imageops::FilterType::Lanczos3,
            )
            .into_rgba8()
    } else {
        image.into_rgba8()
    };
    let pixels = image::imageops::thumbnail(&rgba, 16, 16);
    let edge = (0..16).flat_map(|offset| [(offset, 0), (offset, 15), (0, offset), (15, offset)]);
    let light_background = edge
        .filter(|&(x, y)| {
            let [red, green, blue, alpha] = pixels.get_pixel(x, y).0;
            alpha > 240 && red >= 220 && green >= 220 && blue >= 220
        })
        .count()
        >= 48;
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(ProductPicture::Ready {
        image: Arc::new(RenderImage::new([image::Frame::new(rgba)])),
        light_background,
    })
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

    #[test]
    fn product_photo_urls_encode_published_punctuation() {
        for (name, filename) in [
            ("7HZ Crinacle Zero: 2", "7HZ%20Crinacle%20Zero%3A%202"),
            (
                "TRUTHEAR Crinacle Zero:RED",
                "TRUTHEAR%20Crinacle%20Zero%3ARED",
            ),
            (
                "Beyerdynamic DT990 Pro (250 ?)",
                "Beyerdynamic%20DT990%20Pro%20%28250%20%3F%29",
            ),
            (
                "KZ Castor (Harman Target/Silver)",
                "KZ%20Castor%20%28Harman%20Target_Silver%29",
            ),
        ] {
            assert_eq!(
                super::speaker_picture_url(name),
                format!("{}pictures/{filename}.webp", crate::catalog::SITE)
            );
        }
    }

    #[gpui::test]
    async fn returning_to_the_same_viewport_resumes_and_retries_product_photos(
        cx: &mut TestAppContext,
    ) {
        use super::{ProductGallery, ProductPicture, speaker_picture_url};
        use gpui::AppContext;
        use sha2::{Digest, Sha256};

        let temporary = tempfile::tempdir().unwrap();
        let name = "Still visible";
        let unavailable = "Initially unavailable";
        let names: Vec<_> = [unavailable, "Second", "Third", "Fourth", name]
            .map(str::to_owned)
            .into();
        for (target, page) in [
            (ProductGallery::Speakers, Page::Browse),
            (ProductGallery::Headphones, Page::HeadphoneBrowse),
        ] {
            let local = LocalState::open(Some(temporary.path()));
            let cache = local.public_asset_directory().unwrap();
            std::fs::create_dir_all(&cache).unwrap();
            let path = cache.join(format!(
                "{:x}.asset",
                Sha256::digest(speaker_picture_url(name))
            ));
            image::RgbaImage::from_pixel(20, 40, image::Rgba([20, 40, 80, 255]))
                .save_with_format(&path, image::ImageFormat::Png)
                .unwrap();
            let recovery = cache.join(format!(
                "{:x}.asset",
                Sha256::digest(speaker_picture_url(unavailable))
            ));

            let app = cx.new(|cx| SpinoramaApp::with_local_state(local, cx));
            app.update(cx, |app, cx| {
                app.page = page;
                app.update_product_visibility(target, names.clone(), cx);
                app.page = Page::Settings;
            });
            cx.run_until_parked();
            app.update(cx, |app, cx| {
                assert!(!app.product_pictures(target).loaded.contains_key(name));
                app.page = page;
                app.update_product_visibility(target, names.clone(), cx);
            });
            cx.run_until_parked();
            app.update(cx, |app, _| {
                assert!(matches!(
                    app.product_pictures(target).loaded.get(name),
                    Some(ProductPicture::Ready { .. })
                ));
            });

            std::fs::copy(path, &recovery).unwrap();
            app.update(cx, |app, cx| {
                app.update_product_visibility(target, names.clone(), cx);
            });
            cx.run_until_parked();
            app.update(cx, |app, cx| {
                assert!(matches!(
                    app.product_pictures(target).loaded.get(unavailable),
                    Some(ProductPicture::Unavailable)
                ));
                app.retry_product_pictures(cx);
                assert!(matches!(
                    app.product_pictures(target).loaded.get(name),
                    Some(ProductPicture::Ready { .. })
                ));
                app.update_product_visibility(target, names.clone(), cx);
            });
            cx.run_until_parked();
            app.update(cx, |app, _| {
                assert!(matches!(
                    app.product_pictures(target).loaded.get(unavailable),
                    Some(ProductPicture::Ready { .. })
                ));
            });
            std::fs::remove_file(recovery).unwrap();
        }
    }

    #[gpui::test]
    async fn scrolling_back_reuses_catalogue_rows_and_decoded_pictures(cx: &mut TestAppContext) {
        use sha2::{Digest, Sha256};
        use std::{rc::Rc, sync::Arc};

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let name = "Model 000";
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let path = cache.join(format!(
            "{:x}.asset",
            Sha256::digest(super::speaker_picture_url(name))
        ));
        image::RgbaImage::from_pixel(20, 40, image::Rgba([20, 40, 80, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();

        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.page = Page::Browse;
            app.speakers = (0..100).map(|i| format!("Model {i:03}")).collect();
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.), px(720.)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let loaded = |app: &SpinoramaApp| match app.browse.pictures.loaded.get(name) {
            Some(super::ProductPicture::Ready { image, .. }) => image.clone(),
            _ => panic!("first product thumbnail should be ready"),
        };
        let (first_image, first_rows) = window
            .update(&mut cx, |app, _, cx| {
                let image = loaded(app);
                let rows = app.catalogue_results().rows;
                app.browse
                    .scroll
                    .scroll_to_item_strict(12, gpui::ScrollStrategy::Top);
                cx.notify();
                (image, rows)
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("browse-speaker-0").is_none());
        // Returning must work even if the original file is no longer available.
        std::fs::remove_file(path).unwrap();
        window
            .update(&mut cx, |app, _, cx| {
                app.browse
                    .scroll
                    .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("browse-speaker-0").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert!(Arc::ptr_eq(&first_image, &loaded(app)));
                assert!(Rc::ptr_eq(&first_rows, &app.catalogue_results().rows));
                app.browse.query = "Model 099".into();
                let filtered = app.catalogue_results();
                assert_eq!(filtered.rows.len(), 1);
                assert_eq!(filtered.rows[0].name, "Model 099");
            })
            .unwrap();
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
        assert!(cx.debug_bounds("export-data-csv").is_none());
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("down down enter");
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
    async fn full_catalog_card_aligns_specs_above_its_footer(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            let measurement = &mut catalog["A Pair"]["measurements"]["alt"];
            measurement["estimates"]["ref_band"] = serde_json::json!(0.6);
            measurement["specifications"] = serde_json::json!({"SPL": {"peak": 124}});
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.browse.query = "A Pair".into();
            app.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        for width in [320.0, 1200.0] {
            cx.simulate_window_resize(window.into(), size(px(width), px(960.0)));
            cx.run_until_parked();
            let card = cx.debug_bounds("catalog-grid-card-0").unwrap();
            let footer = cx.debug_bounds("catalog-measurements-0").unwrap();
            let price = cx.debug_bounds("catalog-price-text-0").unwrap();
            let mut bottom = price.top();
            for selector in [
                "catalog-price-text-0",
                "catalog-score-text-0",
                "catalog-bass-text-0",
                "catalog-flatness-text-0",
                "catalog-power-text-0",
                "catalog-spl-text-0",
            ] {
                let spec = cx.debug_bounds(selector).expect(selector);
                assert_eq!(spec.left(), price.left(), "{selector} at {width}px");
                assert_eq!(
                    spec.size.height,
                    px(super::CATALOG_SPEC_LINE_HEIGHT),
                    "{selector}"
                );
                assert!(spec.top() >= bottom, "{selector} at {width}px");
                assert!(spec.right() < card.right(), "{selector} at {width}px");
                bottom = spec.bottom();
            }
            assert!(
                bottom < footer.top(),
                "Specs overlap the footer at {width}px"
            );
            assert!(footer.bottom() < card.bottom(), "Footer clips at {width}px");
        }
    }

    #[gpui::test]
    async fn catalog_footer_opens_single_and_overflow_measurements_by_version(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.browse.kind = Some(super::ProductGallery::Speakers);
            app.browse.query = "B Single".to_owned();
            let mut data: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            for version in [
                "grille-on",
                "no-grille",
                "horizontal",
                "vertical",
                "vented",
                "sealed",
            ] {
                data["A Pair"]["measurements"][version] = serde_json::json!({
                    "origin": "Vendors-Vendor"
                });
            }
            app.catalog = Some(serde_json::from_value(data).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "card-source-0-0");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.selected_speaker.as_deref(), Some("B Single"));
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
            })
            .unwrap();
        click(&mut cx, "breadcrumb-home");
        window
            .update(&mut cx, |app, _, cx| {
                app.browse.query = "A Pair".to_owned();
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("card-source-0-0").is_none());
        click(&mut cx, "card-sources-0-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn unified_catalog_defaults_to_grid_and_keeps_its_view_on_return(
        cx: &mut TestAppContext,
    ) {
        use super::ProductGallery;
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.headphones.catalog = Some(
                serde_json::from_str(
                    r#"{
                "Acme Buds": {"brand":"Acme","shape":"in-ear","default_measurement":"v1",
                    "measurements":{"v1":{"origin":"Fixture"}}}
            }"#,
                )
                .unwrap(),
            );
            app.headphones.load = LoadState::Loaded;
            app.browse.kind = None;
            app.browse.search.sort = crate::analytics::Rank::Name;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(1000.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let search = cx.debug_bounds("browse-search").unwrap();
        let first = cx.debug_bounds("browse-speaker-0").unwrap();
        let second = cx.debug_bounds("browse-headphone-1").unwrap();
        assert!(search.bottom() <= first.top());
        assert_eq!(first.top(), second.top());
        assert!(first.right() < second.left());
        assert!(first.size.height > px(88.0));

        assert!(cx.debug_bounds("browse-list").is_some());
        assert!(cx.debug_bounds("browse-ranking").is_none());
        // Speakers and Headphones live on separate root tabs (no All|Speakers|Headphones toggle).
        assert!(cx.debug_bounds("browse-all-types").is_none());
        assert!(cx.debug_bounds("browse-speakers").is_none());
        assert!(cx.debug_bounds("browse-headphones").is_none());
        click(&mut cx, "browse-list");
        assert_eq!(
            cx.debug_bounds("browse-speaker-0").unwrap().size.height,
            px(88.0)
        );
        click(&mut cx, "browse-grid");
        click(&mut cx, "card-source-0-1");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
                assert_eq!(app.speaker_back, Page::Browse);
            })
            .unwrap();
        // Opening a measurement keeps both pointer routes to global search available.
        click(&mut cx, "command-palette-open");
        window
            .update(&mut cx, |app, _, _| assert!(app.palette_open))
            .unwrap();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "search-app");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.palette_open);
                assert!(!app.root_menu_open);
            })
            .unwrap();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        click(&mut cx, "breadcrumb-home");
        click(&mut cx, "browse-speaker-0");
        let path = cx.debug_bounds("breadcrumbs").unwrap();
        let mut left = path.left();
        for id in [
            "breadcrumb-home",
            "product-model",
            "product-origin-trigger",
            "product-measurement-trigger",
            "open-speaker-info",
            "product-graphs",
            "product-eq",
            "product-graph-eq",
        ] {
            let segment = cx.debug_bounds(id).expect(id);
            assert!(
                segment.left() >= left && segment.right() <= path.right(),
                "{id} {segment:?} outside {path:?}"
            );
            assert!(
                segment.top() >= path.top() && segment.bottom() <= path.bottom(),
                "{id} {segment:?} outside {path:?}"
            );
            left = segment.right();
        }
        assert!(cx.debug_bounds("open-root-menu").unwrap().left() >= path.right());
        click(&mut cx, "product-graphs");
        click(&mut cx, "open-speaker-info");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::SpeakerInfo);
            })
            .unwrap();
        click(&mut cx, "breadcrumb-home");
        assert!(cx.debug_bounds("open-root-menu").is_none());
        click(&mut cx, "menu-headphones");
        assert!(cx.debug_bounds("browse-headphone-0").is_some());
        assert!(cx.debug_bounds("browse-speaker-0").is_none());
        click(&mut cx, "browse-headphone-0");
        click(&mut cx, "breadcrumb-home");
        assert!(cx.debug_bounds("browse-speaker-0").is_some());
    }

    #[gpui::test]
    async fn desktop_menu_navigates_and_hides_for_full_screen(cx: &mut TestAppContext) {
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
        let toolbar = cx.debug_bounds("browse-header").unwrap();
        let row = cx.debug_bounds("browse-speaker-0").unwrap();
        assert!(toolbar.bottom() <= row.top());
        assert!(cx.debug_bounds("mobile-navigation").is_none());
        click(&mut cx, "browse-search");
        cx.simulate_input("Pair");
        cx.run_until_parked();
        assert!(cx.debug_bounds("desktop-navigation-rail").is_some());
        let collapsed_rail = cx.debug_bounds("desktop-navigation-rail").unwrap();
        click(&mut cx, "desktop-rail-toggle");
        let expanded_rail = cx.debug_bounds("desktop-navigation-rail").unwrap();
        assert!(expanded_rail.size.width > collapsed_rail.size.width);
        // Expanded rail exposes the same quick customizations as the dropdown menu.
        assert!(cx.debug_bounds("rail-theme-dark").is_some());
        assert!(cx.debug_bounds("rail-units-imperial").is_some());
        assert!(cx.debug_bounds("rail-cols-2").is_some());
        click(&mut cx, "rail-theme-dark");
        window
            .update(&mut cx, |_, _, cx| {
                assert!(
                    cx.global::<gpui_ui_kit::theme::ThemeState>()
                        .theme
                        .variant
                        .is_dark()
                );
            })
            .unwrap();
        click(&mut cx, "rail-theme-light");
        window
            .update(&mut cx, |_, _, cx| {
                assert!(
                    !cx.global::<gpui_ui_kit::theme::ThemeState>()
                        .theme
                        .variant
                        .is_dark()
                );
            })
            .unwrap();
        click(&mut cx, "desktop-rail-toggle");
        click(&mut cx, "open-explore");
        click(&mut cx, "explore-pareto");
        let chart = cx.debug_bounds("statistics-chart").unwrap();
        assert!(toolbar.bottom() <= chart.top());
        assert!(cx.debug_bounds("breadcrumb-trail").is_some());
        assert!(cx.debug_bounds("statistics-chart").is_some());
        click(&mut cx, "statistics-full-screen");
        assert!(cx.debug_bounds("open-root-menu").is_none());
        assert!(cx.debug_bounds("desktop-navigation-rail").is_none());
        assert!(cx.debug_bounds("statistics-chart").unwrap().size.height >= chart.size.height);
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
        assert!(cx.debug_bounds("mobile-navigation").is_some());
        assert!(cx.debug_bounds("open-explore").is_some());
        assert!(cx.debug_bounds("browse-speaker-0").is_some());
    }

    #[gpui::test]
    async fn phone_navigation_opens_saved_and_preserves_browse(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.browse.query = "Pair".into();
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(320.0), px(568.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let bar = cx.debug_bounds("mobile-navigation").unwrap();
        assert!(bar.top() >= cx.debug_bounds("browse-search").unwrap().bottom());
        assert_eq!(bar.bottom(), px(568.0));
        let header = cx.debug_bounds("browse-header").unwrap();
        let mut left = header.left();
        for id in [
            "open-root-menu",
            "browse-search",
            "browse-filters",
            "browse-sort-menu",
        ] {
            let control = cx.debug_bounds(id).expect(id);
            assert!(
                control.left() >= left && control.right() <= header.right(),
                "{id}: {control:?}"
            );
            assert!(control.center().y >= header.top() && control.center().y <= header.bottom());
            left = control.right();
        }
        assert!(cx.debug_bounds("command-palette-open").is_none());
        for id in [
            "sidebar-browse",
            "menu-headphones",
            "open-compare",
            "open-explore",
        ] {
            let item = cx.debug_bounds(id).unwrap();
            assert!(item.left() >= bar.left() && item.right() <= bar.right());
            assert!(item.size.height >= px(48.0));
        }
        click(&mut cx, "open-explore");
        click(&mut cx, "sidebar-browse");
        assert!(cx.debug_bounds("browse-speaker-0").is_some());
        window
            .update(&mut cx, |app, _, _| assert_eq!(app.browse.query, "Pair"))
            .unwrap();
    }

    #[gpui::test]
    async fn browse_filters_use_a_drawer_or_a_full_screen(cx: &mut TestAppContext) {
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

        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        click(&mut cx, "browse-filters");
        let panel = cx
            .debug_bounds("speaker-filter-controls")
            .expect("filter screen");
        assert!(panel.size.width > px(300.0));
        assert!(cx.debug_bounds("browse-header").is_none());
        click(&mut cx, "browse-quality-0");
        click(&mut cx, "cancel-filters");
        assert!(cx.debug_bounds("browse-header").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.browse.search.active_filters(), 0);
            })
            .unwrap();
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
                    .0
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
        click(&mut cx, "product-eq");
        click(&mut cx, "open-root-menu");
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
        for _ in 0..2 {
            click(&mut cx, "open-root-menu");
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
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
                assert_eq!(app.selected_version.as_deref(), Some("alt"));
                assert!(app.pictures_only());
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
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
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("cea-notes-list").is_some());
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("cea-notes-list").is_none());
        assert!(
            window
                .update(&mut cx, |app, _, _| app.freq_spl_zoom.is_zoomed())
                .expect("return to the zoomed chart")
        );
        click(&mut cx, "open-root-menu");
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

        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        let (page, query) = window
            .update(&mut cx, |app, _, _| (app.page, app.browse.query.clone()))
            .expect("read browsing state");
        assert_eq!(page, Page::Browse);
        assert_eq!(query, "r3 kef");
    }
}
