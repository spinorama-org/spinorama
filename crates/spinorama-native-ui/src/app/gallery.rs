use super::SpinoramaApp;
use super::navigation::Page;
use crate::catalog::MeasurementRef;
use crate::comparison::image_url;
use crate::preferences::GalleryColumns;
use crate::types::GRAPH_CATALOG;
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, FontWeight, Image, ObjectFit, Pixels,
    Point, RenderImage, Role, Task, UniformListDecoration, UniformListScrollHandle, WeakEntity,
    Window, div, img, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, Spinner};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

// Keep chart labels legible in the published thumbnails. Narrow windows use one column.
const MIN_CARD_WIDTH: f32 = 256.0;
// Keep enough space for the header and the next chart on tall desktop windows.
const MAX_PREVIEW_HEIGHT: f32 = 432.0;
// Limit preview textures while keeping small graph labels readable on high-density screens.
const MAX_PREVIEW_PIXELS: u32 = 1280;
// Bound requests across scrolls and measurement switches.
const MAX_IN_FLIGHT: usize = 3;

#[derive(Clone)]
enum Preview {
    Loading,
    Ready {
        thumbnail: Arc<RenderImage>,
        saved: Option<Arc<Image>>,
    },
    Unavailable,
}

#[derive(Default)]
enum Filter {
    #[default]
    All,
    CheckingSaved,
    Saved(Rc<[usize]>),
}

impl Filter {
    fn saved_only(&self) -> bool {
        !matches!(self, Self::All)
    }
}

#[derive(Default)]
pub(super) struct Gallery {
    measurement: Option<MeasurementRef>,
    filter: Filter,
    generation: u64,
    visible: Vec<usize>,
    previews: Rc<HashMap<usize, Preview>>,
    // Slow online previews should not delay reading saved images.
    in_flight: [usize; 2],
    scroll: UniformListScrollHandle,
}

impl Gallery {
    fn select(&mut self, measurement: MeasurementRef, cx: &mut App) {
        if self.measurement.as_ref() != Some(&measurement) {
            self.measurement = Some(measurement);
            self.filter = Filter::All;
            self.reset_view(cx);
        }
    }

    fn reset_view(&mut self, cx: &mut App) {
        self.generation = self.generation.wrapping_add(1);
        self.visible.clear();
        let old = std::mem::take(&mut self.previews);
        cx.defer(move |cx| {
            for preview in old.values() {
                if let Preview::Ready { thumbnail, .. } = preview {
                    cx.drop_image(thumbnail.clone(), None);
                }
            }
        });
        self.scroll = UniformListScrollHandle::default();
    }
}

struct VisibleGraphs {
    app: WeakEntity<SpinoramaApp>,
    generation: u64,
    graphs: Rc<[usize]>,
    columns: usize,
}

impl UniformListDecoration for VisibleGraphs {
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
        let start = (rows.start * self.columns).min(self.graphs.len());
        let end = (rows.end * self.columns).min(self.graphs.len());
        let graphs = self.graphs[start..end].to_vec();
        let app = self.app.clone();
        let generation = self.generation;
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| {
                app.update_gallery_visibility(generation, graphs, cx)
            });
        });
        div().size_0().into_any_element()
    }
}

impl SpinoramaApp {
    pub(super) fn open_full_plot(&mut self) {
        if self.page == Page::GraphGallery {
            self.gallery_return = true;
        }
        self.page = Page::Speaker;
        self.options_menu_open = None;
    }

    pub(super) fn open_gallery(&mut self, cx: &mut Context<Self>) {
        if let Some(measurement) = self.selected_published_plot() {
            self.gallery.select(measurement, cx);
            self.page = Page::GraphGallery;
            cx.notify();
        }
    }

    fn toggle_saved_gallery(&mut self, cx: &mut Context<Self>) {
        self.gallery.reset_view(cx);
        if self.gallery.filter.saved_only() {
            self.gallery.filter = Filter::All;
            cx.notify();
            return;
        }
        let Some(measurement) = self.gallery.measurement.as_ref() else {
            return;
        };
        let task =
            self.scan_saved_speaker_images(measurement, self.speaker_image_graphs(measurement), cx);
        self.gallery.filter = Filter::CheckingSaved;
        let generation = self.gallery.generation;
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let graphs = task.await;
            let _ = app.update(cx, |app, cx| {
                if app.gallery.generation == generation {
                    app.gallery.filter = Filter::Saved(graphs.into());
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn scan_saved_speaker_images(
        &self,
        measurement: &MeasurementRef,
        graphs: Vec<usize>,
        cx: &Context<Self>,
    ) -> Task<Vec<usize>> {
        let measurement = measurement.clone();
        let assets = self.public_assets().offline();
        cx.background_executor().spawn(async move {
            graphs
                .into_iter()
                .filter(|&index| {
                    let url = image_url(&measurement, GRAPH_CATALOG[index].picture_measurement());
                    assets.has_saved_picture(&url)
                })
                .collect()
        })
    }

    fn update_gallery_visibility(
        &mut self,
        generation: u64,
        graphs: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::GraphGallery
            || self.gallery.generation != generation
            || self.gallery.visible == graphs
        {
            return;
        }
        self.gallery.visible = graphs;
        Rc::make_mut(&mut self.gallery.previews).retain(|index, preview| {
            if matches!(preview, Preview::Loading) || self.gallery.visible.contains(index) {
                return true;
            }
            if let Preview::Ready { thumbnail, .. } = preview {
                cx.drop_image(thumbnail.clone(), None);
            }
            false
        });
        self.load_visible_gallery_previews(cx);
    }

    fn load_visible_gallery_previews(&mut self, cx: &mut Context<Self>) {
        let Some(measurement) = self.gallery.measurement.as_ref() else {
            return;
        };
        let saved_only = self.gallery.filter.saved_only();
        let queue = usize::from(saved_only);
        while self.gallery.in_flight[queue] < MAX_IN_FLIGHT {
            let Some(index) = self
                .gallery
                .visible
                .iter()
                .copied()
                .find(|index| !self.gallery.previews.contains_key(index))
            else {
                break;
            };
            let url = image_url(measurement, GRAPH_CATALOG[index].picture_measurement());
            let generation = self.gallery.generation;
            Rc::make_mut(&mut self.gallery.previews).insert(index, Preview::Loading);
            self.gallery.in_flight[queue] += 1;
            let mut assets = self.public_assets();
            assets.online &= !saved_only;
            let task = self.data_task(
                async move {
                    let picture = assets.picture(url).await?;
                    let thumbnail = decode_preview(&picture.value.bytes)?;
                    Ok(Preview::Ready {
                        thumbnail,
                        saved: saved_only.then_some(picture.value),
                    })
                },
                cx,
            );
            cx.spawn(async move |app: WeakEntity<Self>, cx| {
                let preview = task.await.unwrap_or(Preview::Unavailable);
                let _ = app.update(cx, |app, cx| {
                    app.gallery.in_flight[queue] -= 1;
                    if app.gallery.generation == generation {
                        let store = Rc::make_mut(&mut app.gallery.previews);
                        if app.gallery.visible.contains(&index) {
                            store.insert(index, preview);
                            cx.notify();
                        } else {
                            store.remove(&index);
                        }
                    }
                    if app.page == Page::GraphGallery {
                        app.load_visible_gallery_previews(cx);
                    }
                });
            })
            .detach();
        }
    }

    pub(super) fn render_gallery(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let header = self.render_navigation(cx);
        let Some(measurement) = &self.gallery.measurement else {
            return div().size_full().child(header);
        };
        let gap = design.spacing.control_gap;
        let columns = fitted_columns(
            self.local_state.values().gallery_columns,
            self.content_width,
            gap,
        );
        let width = (self.content_width - gap * (columns - 1) as f32) / columns as f32;
        let height = (width * 0.57).min(MAX_PREVIEW_HEIGHT);
        let saved_only = self.gallery.filter.saved_only();
        let graphs: Rc<[usize]> = match &self.gallery.filter {
            Filter::All => self.speaker_image_graphs(measurement).into(),
            Filter::CheckingSaved => Rc::from([]),
            Filter::Saved(graphs) => graphs.clone(),
        };
        let measure_label = format!("{} · {}", measurement.speaker, measurement.label());
        let rows = graphs.len().div_ceil(columns);
        let previews = self.gallery.previews.clone();
        let app = cx.entity().downgrade();
        let visible = VisibleGraphs {
            app: app.clone(),
            generation: self.gallery.generation,
            graphs: graphs.clone(),
            columns,
        };

        div().size_full().flex().flex_col().child(header).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(design.spacing.control_gap))
                .p(px(design.spacing.card_padding))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(measurement.speaker.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.text_secondary)
                                .child(measurement.label()),
                        )
                        .when(self.local_state.public_asset_directory().is_some(), |el| {
                            let text = if saved_only {
                                "All images"
                            } else {
                                "Saved images"
                            };
                            el.child(Self::plot_control_action(
                                "gallery-saved-filter",
                                Button::new("gallery-saved-filter", text).size(ButtonSize::Sm),
                                text,
                                cx,
                                |app, _, cx| app.toggle_saved_gallery(cx),
                            ))
                        }),
                )
                .when(matches!(self.gallery.filter, Filter::CheckingSaved), |el| {
                    el.child(div().child("Checking saved images…"))
                })
                .when(rows == 0 && !saved_only, |el| {
                    el.child(
                        div()
                            .id("gallery-no-public-plots")
                            .role(Role::Group)
                            .aria_label("No public plot images for this measurement.")
                            .text_color(theme.text_secondary)
                            .child("No public plot images for this measurement."),
                    )
                })
                .when(
                    matches!(&self.gallery.filter, Filter::Saved(graphs) if graphs.is_empty()),
                    |el| {
                        el.child(
                            div()
                                .id("gallery-no-saved-images")
                                .debug_selector(|| "gallery-no-saved-images".into())
                                .role(Role::Group)
                                .aria_label("No saved images for this measurement.")
                                .text_color(theme.text_secondary)
                                .child("No saved images for this measurement."),
                        )
                    },
                )
                .when(saved_only && !graphs.is_empty(), |el| {
                    let count = graphs.len();
                    let status = if count == 1 {
                        "1 saved image".into()
                    } else {
                        format!("{count} saved images")
                    };
                    el.child(
                        div()
                            .id("gallery-saved-count")
                            .role(Role::Status)
                            .aria_label(status.clone())
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(status),
                    )
                })
                .when(rows != 0, |el| {
                    el.child(
                        uniform_list("gallery-rows", rows, move |range, _, cx| {
                            range
                                .map(|row| {
                                    div().flex().gap(px(gap)).pb(px(gap)).children(
                                        graphs[row * columns
                                            ..((row + 1) * columns).min(graphs.len())]
                                            .iter()
                                            .map(|&index| {
                                                graph_card(
                                                    index,
                                                    &app,
                                                    previews.get(&index),
                                                    (width, height),
                                                    saved_only.then_some(measure_label.as_str()),
                                                    cx,
                                                )
                                            }),
                                    )
                                })
                                .collect()
                        })
                        .track_scroll(&self.gallery.scroll)
                        .with_decoration(visible)
                        .flex_1()
                        .min_h_0(),
                    )
                }),
        )
    }
}

fn fitted_columns(choice: GalleryColumns, width: f32, gap: f32) -> usize {
    [4, 2, 1]
        .into_iter()
        .find(|&count| {
            count <= choice.count()
                && count as f32 * MIN_CARD_WIDTH + (count - 1) as f32 * gap <= width
        })
        .unwrap_or(1)
}

fn decode_preview(bytes: &[u8]) -> Result<Arc<RenderImage>, String> {
    let image = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    let mut pixels = if image.width().max(image.height()) > MAX_PREVIEW_PIXELS {
        image
            .resize(
                MAX_PREVIEW_PIXELS,
                MAX_PREVIEW_PIXELS,
                image::imageops::FilterType::Triangle,
            )
            .into_rgba8()
    } else {
        image.into_rgba8()
    };
    // GPUI's RenderImage stores BGRA pixels.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

fn graph_card(
    index: usize,
    app: &WeakEntity<SpinoramaApp>,
    preview: Option<&Preview>,
    (width, height): (f32, f32),
    saved_label: Option<&str>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let graph = &GRAPH_CATALOG[index];
    let app = app.clone();
    let saved = match preview {
        Some(Preview::Ready {
            saved: Some(image), ..
        }) => Some(image.clone()),
        _ => None,
    };
    let openable = saved_label.is_none() || saved.is_some();
    let label = saved_label.map(|measurement| format!("{} · {measurement}", graph.label));
    let open = move |window: &mut Window, cx: &mut App| {
        let _ = app.update(cx, |app, cx| {
            if let Some((image, label)) = saved.as_ref().zip(label.as_ref()) {
                app.open_picture_viewer(image.clone(), label.clone(), true, window, cx);
            } else if openable {
                app.show_speaker_graph(index, cx);
                app.open_full_plot();
                cx.notify();
            }
        });
    };
    let accessible = open.clone();
    let keyboard = open.clone();
    let picture = div()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .text_color(theme.text_secondary);
    let picture = match preview {
        Some(Preview::Ready { thumbnail, .. }) => picture.child(
            img(thumbnail.clone())
                .size_full()
                .object_fit(ObjectFit::Contain),
        ),
        Some(Preview::Unavailable) => picture.child("Preview unavailable"),
        Some(Preview::Loading) | None => picture.child(Spinner::new()),
    };
    div()
        .id(("gallery-graph", index))
        .debug_selector(move || format!("gallery-graph-{index}"))
        .role(if openable { Role::Button } else { Role::Group })
        .aria_label(if saved_label.is_some() {
            format!("Saved image · {}", graph.label)
        } else {
            format!("Open {}", graph.label)
        })
        .w(px(width))
        .flex_shrink_0()
        .overflow_hidden()
        .border_1()
        .border_color(theme.border)
        .rounded_md()
        .bg(theme.surface)
        .hover(|el| el.bg(theme.surface_hover))
        .focus(|el| el.border_color(theme.focus_ring))
        .when(openable, |el| {
            el.tab_index(0)
                .cursor_pointer()
                .on_click(move |_, window, cx| open(window, cx))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    accessible(window, cx)
                })
                .on_key_down(move |event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                        keyboard(window, cx);
                        cx.stop_propagation();
                    }
                })
        })
        .child(
            div()
                .px_3()
                .py_2()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(graph.label),
        )
        .child(picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};
    use sha2::{Digest, Sha256};

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"))
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }
    /// Opens a toolkit Select and picks an option by keyboard,
    /// stepping from the current selection (negative = up).
    fn pick_open(cx: &mut VisualTestContext, steps: i32) {
        let key = if steps < 0 { "up" } else { "down" };
        for _ in 0..steps.unsigned_abs() {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    fn pick(cx: &mut VisualTestContext, trigger: &'static str, steps: i32) {
        click(cx, trigger);
        let key = if steps < 0 { "up" } else { "down" };
        for _ in 0..steps.unsigned_abs() {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn gallery_shows_the_public_plots_for_the_selected_variant(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(Catalog::parse(
                br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr",
                     "measurements":{"asr":{"origin":"ASR",
                     "plot_images":{"reference":["On Axis"],"eq":["CEA2034"]}},
                     "archive":{"origin":"Vendors-Metadata","plot_images":{"reference":[],"eq":[]}}}}}"#,
            ).unwrap());
            app.open_catalog_speaker("KEF R3", cx);
            assert_eq!(app.picture_measurement(), "On Axis");
            app.open_gallery(cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("gallery-graph-2").is_some());
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
        click(&mut cx, "gallery-graph-2");
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() == Ok("1") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Copy link"));
        }
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.picture_measurement(), "On Axis");
                let eq = app
                    .catalog
                    .as_ref()
                    .unwrap()
                    .measurements("KEF R3")
                    .find(|m| m.version == "asr_eq")
                    .unwrap();
                app.show_catalog_variant(eq, None, cx);
                app.open_gallery(cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("gallery-graph-0").is_some());
        assert!(cx.debug_bounds("gallery-graph-2").is_none());
        window
            .update(&mut cx, |app, _, cx| {
                app.open_website_link(
                    "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
                    cx,
                );
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.picture_measurement(), "CEA2034");
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("copy-speaker-link").is_none());
        window
            .update(&mut cx, |app, _, cx| {
                app.open_website_link(
                    "https://www.spinorama.org/speakers/KEF%20R3/Metadata/index_archive.html",
                    cx,
                );
                app.open_gallery(cx);
            })
            .unwrap();
        cx.run_until_parked();
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() == Ok("1") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("No public plot images for this measurement."));
        }
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
    }

    #[gpui::test]
    async fn saved_images_use_the_exact_measurement_and_keep_the_gallery_open(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let catalog = Catalog::parse(
            br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr","measurements":{
                "asr":{"origin":"ASR","plot_images":{"reference":["CEA2034","On Axis","SPL Horizontal"],"eq":[]}},
                "eac":{"origin":"ErinsAudioCorner","plot_images":{"reference":["CEA2034"],"eq":[]}}
            }}}"#,
        )
        .unwrap();
        let asr = catalog.default_measurement("KEF R3").unwrap();
        let eac = catalog
            .measurements("KEF R3")
            .find(|m| m.version == "eac")
            .unwrap();
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let cache_path = |measurement, graph| {
            cache.join(format!(
                "{:x}.asset",
                Sha256::digest(image_url(measurement, graph))
            ))
        };
        for path in [cache_path(&asr, "On Axis"), cache_path(&eac, "CEA2034")] {
            image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        }
        std::fs::write(
            cache_path(&asr, "SPL Horizontal"),
            b"RIFF\x00\x00\x00\x00WEBP",
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.open_catalog_speaker("KEF R3", cx);
            app.open_gallery(cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "gallery-saved-filter");
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() == Ok("1") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("1 saved image"));
            assert!(!tree.contains("Saved image · SPL Horizontal"));
        }
        click(&mut cx, "gallery-graph-2");
        assert!(cx.debug_bounds("picture-viewer-viewport").is_some());
        click(&mut cx, "picture-viewer-done");
        assert!(cx.debug_bounds("gallery-graph-2").is_some());
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
        click(&mut cx, "gallery-saved-filter");
        assert!(cx.debug_bounds("gallery-graph-0").is_some());
        std::fs::remove_file(cache_path(&asr, "On Axis")).unwrap();
        click(&mut cx, "gallery-saved-filter");
        assert!(cx.debug_bounds("gallery-no-saved-images").is_some());
        assert!(cx.debug_bounds("gallery-graph-2").is_none());
    }

    #[gpui::test]
    async fn speaker_picker_marks_saved_images_for_the_exact_variant(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let catalog = Catalog::parse(br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr","measurements":{
            "asr":{"origin":"ASR","plot_images":{"reference":["CEA2034","On Axis"],"eq":["CEA2034","On Axis"]}}
        }}}"#).unwrap();
        let reference = catalog.default_measurement("KEF R3").unwrap();
        let eq = catalog
            .measurements("KEF R3")
            .find(|m| m.version == "asr_eq")
            .unwrap();
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let cache_path = |measurement, graph| {
            cache.join(format!(
                "{:x}.asset",
                Sha256::digest(image_url(measurement, graph))
            ))
        };
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        for path in [
            cache_path(&reference, "On Axis"),
            cache_path(&eq, "CEA2034"),
        ] {
            picture
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        }
        std::fs::write(
            cache_path(&reference, "CEA2034"),
            b"RIFF\x00\x00\x00\x00WEBP",
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.open_website_link(
                "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
                cx,
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let assert_labels = |cx: &mut VisualTestContext, saved: &str, missing: &str| {
            if let Some(tree) = window
                .update(cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
            {
                assert!(tree.contains(&format!("Saved image · {saved}")), "{tree}");
                assert!(
                    !tree.contains(&format!("Saved image · {missing}")),
                    "{tree}"
                );
            }
        };
        click(&mut cx, "speaker-graph-picker-trigger");
        assert_labels(&mut cx, "On Axis", "CEA2034");
        pick_open(&mut cx, 1);
        assert!(cx.debug_bounds("speaker-picture-zoom").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.picture_measurement(), "On Axis");
                app.open_website_link(
                    "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr_eq/On%20Axis.html",
                    cx,
                );
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "speaker-graph-picker-trigger");
        assert_labels(&mut cx, "CEA2034", "On Axis");
        pick_open(&mut cx, -1);
        assert!(cx.debug_bounds("speaker-picture-zoom").is_some());
    }

    #[gpui::test]
    async fn saved_gallery_columns_fit_the_window_and_open_the_exact_graph(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let catalog = Catalog::parse(
            br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr",
                           "measurements":{"asr":{"origin":"ASR"},"eac":{"origin":"ErinsAudioCorner"}}}}"#,
        )
        .unwrap();
        let measurement = catalog.default_measurement("KEF R3").unwrap();
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        for graph in &GRAPH_CATALOG[..4] {
            let url = image_url(&measurement, graph.picture_measurement());
            image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
                .save_with_format(
                    cache.join(format!("{:x}.asset", Sha256::digest(url))),
                    image::ImageFormat::Png,
                )
                .unwrap();
        }
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.page = Page::Browse;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1440.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "open-settings");
        pick(&mut cx, "settings-gallery-columns-trigger", 2);
        let saved = LocalState::open(Some(temporary.path()));
        assert_eq!(saved.values().gallery_columns, GalleryColumns::Four);

        click(&mut cx, "navigation-back");
        click(&mut cx, "browse-speaker-0");
        click(&mut cx, "open-graph-gallery");
        let card = |cx: &mut VisualTestContext, selector| cx.debug_bounds(selector).unwrap().origin;
        let first = card(&mut cx, "gallery-graph-0");
        let fourth = card(&mut cx, "gallery-graph-3");
        assert_eq!(first.y, fourth.y);
        assert!(fourth.x > first.x);
        window
            .update(&mut cx, |app, _, _| {
                assert!(matches!(
                    app.gallery.previews.get(&2),
                    Some(Preview::Ready { .. })
                ));
                assert_eq!(app.gallery.in_flight, [0, 0]);
            })
            .unwrap();

        click(&mut cx, "gallery-graph-2");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.picture_measurement(), "On Axis");
                assert_eq!(app.selected_published_plot(), Some(measurement));
            })
            .unwrap();
        click(&mut cx, "navigation-back");

        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let first = card(&mut cx, "gallery-graph-0");
        let second = card(&mut cx, "gallery-graph-1");
        assert_eq!(first.x, second.x);
        assert!(second.y > first.y);
    }
}
