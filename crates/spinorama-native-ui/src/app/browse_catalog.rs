//! Speaker and headphone catalog browsing: virtualized grid/list cards,
//! thumbnail loading and LRU caching, search/filter row matching, and list headers.

use super::SpinoramaApp;
use super::headphones::HeadphoneList;
use super::icons::WebsiteIcon;
use super::navigation::{Page, SpeakerList, TOOLBAR_HEIGHT, dismiss_text_input};
use super::product_workspace::Section;
use super::text_input::with_software_keyboard_search;
use crate::catalog::{MeasurementRef, origin_label, version_label};
use crate::speaker_search::SpeakerSearch;
use crate::types::LoadState;
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, FontWeight, HighlightStyle,
    MouseButton, ObjectFit, Pixels, Point, RenderImage, Rgba, Role, ScrollStrategy, Stateful,
    StyledText, UniformListDecoration, UniformListScrollHandle, WeakEntity, Window, div, img, px,
    uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{
    Badge, BadgeSize, BadgeVariant, Button, ButtonSize, ButtonVariant, EmptyState, IconButton,
    IconButtonSize, IconButtonVariant, SearchBar, Select, SelectOption, SelectSize, Spinner,
    SpinnerSize,
};
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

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
pub(super) struct BrowseResults {
    pub(super) rows: Rc<[BrowseRow]>,
    max_details_height: f32,
    errors: Vec<String>,
}

pub(super) struct CachedBrowseRows {
    query: BrowseQuery,
    results: BrowseResults,
}

pub(super) struct BrowseRow {
    pub(super) kind: ProductGallery,
    pub(super) name: String,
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
pub(super) const CATALOG_SPEC_LINE_HEIGHT: f32 = 22.0;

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
    pub(super) fn open_speaker(&mut self, name: String, cx: &mut Context<Self>) {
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

    pub(super) fn browse_rows(&self, query: &str) -> (Vec<BrowseRow>, Vec<String>) {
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
            .when(ranking && have_catalog, |el| {
                el.children(
                    self.ranking_link_button(super::use_phone_display(self.content_width), cx),
                )
            })
            .when(
                !ranking && !super::use_phone_display(self.content_width),
                |el| {
                    let grid_app = cx.entity().downgrade();
                    let list_app = cx.entity().downgrade();
                    let grid_selected = self.browse.grid;
                    el.child(
                        div()
                            .id("browse-grid-area")
                            .debug_selector(|| "browse-grid".into())
                            .aria_selected(grid_selected)
                            .child(
                                IconButton::with_child(
                                    "browse-grid-button",
                                    WebsiteIcon::Grid.element(px(18.0)).text_color(
                                        if grid_selected {
                                            theme.accent
                                        } else {
                                            theme.text_primary
                                        },
                                    ),
                                )
                                .aria_label("Grid view")
                                .variant(IconButtonVariant::Outline)
                                .size(IconButtonSize::Lg)
                                .selected(grid_selected)
                                .on_click(move |_window, cx| {
                                    let _ = grid_app.update(cx, |app, cx| {
                                        if !app.browse.grid {
                                            app.browse.grid = true;
                                            app.browse.reset_scroll();
                                            cx.notify();
                                        }
                                    });
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("browse-list-area")
                            .debug_selector(|| "browse-list".into())
                            .aria_selected(!grid_selected)
                            .child(
                                IconButton::with_child(
                                    "browse-list-button",
                                    WebsiteIcon::List.element(px(18.0)).text_color(
                                        if !grid_selected {
                                            theme.accent
                                        } else {
                                            theme.text_primary
                                        },
                                    ),
                                )
                                .aria_label("List view")
                                .variant(IconButtonVariant::Outline)
                                .size(IconButtonSize::Lg)
                                .selected(!grid_selected)
                                .on_click(move |_window, cx| {
                                    let _ = list_app.update(cx, |app, cx| {
                                        if app.browse.grid {
                                            app.browse.grid = false;
                                            app.browse.reset_scroll();
                                            cx.notify();
                                        }
                                    });
                                }),
                            ),
                    )
                },
            )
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
                el.child(self.menu_button_sized(true, cx))
            })
            .when(
                ranking && !super::use_phone_display(self.content_width),
                |el| {
                    el.child(
                        div()
                            .flex_none()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Ranking"),
                    )
                },
            )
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

    pub(super) fn catalogue_results(&mut self) -> BrowseResults {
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
                                .when(count == 0 && loading, |el| el.child("Loading products…"))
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
}

pub(super) fn decode_product_thumbnail(bytes: &[u8]) -> Result<ProductPicture, String> {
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
