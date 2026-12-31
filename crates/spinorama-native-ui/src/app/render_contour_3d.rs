use super::{
    CONTOUR_SPL_RANGE, ColorbarColors, ColorbarLayout, SpinoramaApp, Surface3DConfigKey,
    contour_views, directivity_controls, render_contour_colorbar, render_vertical_colorbar,
    vertical_colorbar_column,
};
use crate::api::ContourPlotData;
use d3rs::gpu3d::{Surface3DElement, Surface3DState, SurfaceData as Surface3DData};
use gpui::prelude::*;
use gpui::*;
use gpui_design::DesignExt;
use gpui_ui_kit::theme::{Theme, ThemeExt};

/// Whether a 3D surface colorbar should sit vertically on the right (`true`)
/// or horizontally below the graph (`false`).
///
/// Vertical phone / portrait layouts and narrow containers place the colorbar
/// underneath so the 3D view keeps full horizontal width.
pub(super) fn surface_3d_side_colorbar(width: f32, height: f32, portrait_viewport: bool) -> bool {
    !portrait_viewport && width >= 420.0 && width > height
}

/// Wraps a 3D surface viewport with a slim responsive SPL colorbar:
/// - Wide / horizontal layouts: slim vertical bar (`10 px` default width, half
///   of `d3rs`'s baked-in `20 px` bar) flush to the right edge with a tight
///   margin so the 3D scene gets more horizontal space.
/// - Vertical / narrow layouts (such as a phone in portrait orientation):
///   horizontal bar underneath the 3D scene.
pub(super) fn render_surface_3d_with_colorbar(
    surface: impl IntoElement,
    (width, height): (f32, f32),
    portrait_viewport: bool,
    display: crate::types::GraphDisplayOptions,
    theme: &Theme,
) -> Div {
    if !display.colorbar {
        return div()
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().w_full().child(surface));
    }
    let card_scale = (width / 460.0).clamp(0.78, 1.0);
    let font = (10.5 * display.text_size.scale() * card_scale)
        .round()
        .max(8.0);
    let colors = contour_views::ContourColors {
        palette: display.contour_palette,
        bands: display.contour_bands,
    };
    let gap = 4.0_f32;
    if surface_3d_side_colorbar(width, height, portrait_viewport) {
        let auto_thickness = 9.0_f32;
        let colorbar_layout = ColorbarLayout::new(
            display,
            height,
            (height * 0.68).clamp(80.0, 260.0),
            font,
            auto_thickness,
            None,
        );
        let column = vertical_colorbar_column(colorbar_layout.thickness(), font);
        div()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .gap(px(gap))
            .pr(px(2.0))
            .child(div().flex_1().min_w_0().h_full().child(surface))
            .child(render_vertical_colorbar(
                colorbar_layout,
                colors,
                height,
                column,
                false,
                theme,
            ))
    } else {
        let auto_thickness = (8.0 * card_scale).round().max(7.0);
        let colorbar_layout = ColorbarLayout::new(
            display,
            width,
            (width * 0.72).clamp(120.0, 320.0),
            font,
            auto_thickness,
            Some(gap),
        );
        div()
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(gap))
            .child(div().w_full().flex_1().min_h_0().child(surface))
            .child(render_contour_colorbar(
                colorbar_layout,
                true,
                ColorbarColors::Contour(colors),
                theme,
            ))
    }
}

pub(super) fn watch_surface(
    element: Surface3DElement,
    cx: &mut Context<SpinoramaApp>,
) -> Surface3DElement {
    let app = cx.weak_entity();
    let foreground = cx.to_async();
    element.with_failure_handler(move || {
        foreground
            .spawn(async move |cx| {
                let _ = app.update(cx, |_, cx| cx.notify());
            })
            .detach();
    })
}

impl SpinoramaApp {
    /// Render 3D surface plot - SPL as a function of frequency and angle
    pub(super) fn render_surface_3d_plot(
        &mut self,
        show_camera_controls: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let Some(contour_data) = self.active_contour_data() else {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child("No contour data available for this speaker."),
            );
        };

        let interactive_contour = self.contour_view().is_some();
        let axes = if self.chart_only {
            None
        } else {
            self.contour_axes()
        };
        let frame = axes.filter(|_| interactive_contour).map(|axes| {
            let (lo, hi) = axes.log_frequency;
            let first = contour_data.freq[0];
            let last = contour_data.freq[contour_data.freq_count - 1];
            let world_x = |frequency: f64| (2.0 * (frequency.ln() - lo) / (hi - lo) - 1.0) as f32;
            [world_x(first.min(last)), world_x(first.max(last))]
        });
        let probe = self.contour_surface_marker();
        let surface_data = (self.surface_element.is_none()
            || self.surface_data_revision != self.contour_data_revision)
            .then(|| contour_surface_data(contour_data, axes));
        let display = self.speaker_display();
        let text_scale = display.text_size.scale();

        let bg = theme.surface;
        let color_bands = if display.contour_bands {
            contour_views::CONTOUR_BAND_COUNT
        } else {
            0
        };
        let show_colorbar = false;
        let config_key = Surface3DConfigKey {
            colormap: display.contour_palette,
            color_bands,
            wireframe: self.surface_wireframe,
            background_rgb_bits: [bg.r.to_bits(), bg.g.to_bits(), bg.b.to_bits()],
            opacity_bits: self.surface_opacity.to_bits(),
            isolines: self.surface_isolines,
            show_grid: self.surface_show_grid,
            axis_text_scale_bits: text_scale.to_bits(),
            show_colorbar,
            billboard_labels: interactive_contour,
            spherical: false,
            camera_bits: [
                5.4_f32.to_bits(),
                self.surface_rotation_azimuth.to_bits(),
                self.surface_rotation_elevation.to_bits(),
            ],
        };
        // Keep initial camera framing consistent between static pictures and
        // non-fitted 3D views so the front edge is never clipped.
        if self.chart_only {
            let mut state = self.surface_state.borrow_mut();
            state.controls.distance = 5.4;
            state.update_camera();
        }

        // Create element with shared state. Gate set_config behind config_key so
        // interactive camera orbits do not clear Surface3DElement's geometry_cache.
        let surface_element = if let Some(element) = self.surface_element.as_mut() {
            if let Some(data) = surface_data {
                element.set_data(data);
            }
            if self.surface_config_key != Some(config_key) {
                element.set_config(config_key.build_config());
                self.surface_config_key = Some(config_key);
            }
            element.clone()
        } else {
            let Some(data) = surface_data else {
                return div();
            };
            let mut element = Surface3DElement::new(data, config_key.build_config())
                .with_state(self.surface_state.clone());
            if interactive_contour {
                element = watch_surface(element, cx);
            }
            self.surface_element = Some(element.clone());
            self.surface_config_key = Some(config_key);
            element
        };
        self.surface_data_revision = self.contour_data_revision;

        // Colormap / wireframe / isolines / grid / opacity are
        // chosen in the Display options bar.

        // Interactive container for the 3D view — fills remaining space
        let surface_view = div()
            .when_some(frame, |el, mesh_x| {
                let state = self.surface_state.clone();
                let fit = self.surface_fit.clone();
                el.on_children_prepainted(move |bounds, _, _| {
                    if let Some(bounds) = bounds.first() {
                        fit_surface(
                            &fit,
                            &mut state.borrow_mut(),
                            bounds.size,
                            mesh_x,
                            text_scale,
                        );
                    }
                })
            })
            .id("surface-3d-view")
            .debug_selector(|| "surface-3d-view".into())
            .relative()
            .when(!self.chart_only, |el| {
                self.bind_orbit_keyboard(directivity_controls::OrbitPlot::Surface, el, cx)
            })
            .flex_1()
            .w_full()
            .bg(theme.surface)
            .when(!self.chart_only, |el| el.overflow_hidden())
            .child(surface_element)
            .when_some(probe, |el, position| {
                el.child(self.render_surface_probe(position))
            });
        let surface_view = if self.chart_only {
            surface_view
        } else {
            let (surface_view, viewport_height) = directivity_controls::bind_orbit_surface(
                surface_view,
                self.surface_state.clone(),
                Some(self.directivity_focus.clone()),
                cx,
            );
            surface_view.on_scroll_wheel(cx.listener(
                move |this, event: &ScrollWheelEvent, _, cx| {
                    if this.orbit_touches.is_active() {
                        cx.stop_propagation();
                        return;
                    }
                    let mut state = this.surface_state.borrow_mut();
                    if event.modifiers.shift && !event.modifiers.control {
                        let (dx, dy) = directivity_controls::wheel_pixel_delta(event.delta);
                        directivity_controls::pan_orbit(
                            &mut state,
                            Point::default(),
                            point(px(dx), px(dy)),
                            viewport_height.get(),
                        );
                    } else {
                        let delta = match event.delta {
                            ScrollDelta::Lines(lines) => lines.y * 0.5,
                            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) * 0.01,
                        };
                        state.controls.zoom(delta);
                        state.update_camera();
                    }
                    cx.notify();
                },
            ))
        };

        // Headless (chart-only) pictures carry the payload title and
        // no interactive controls, using the same slim responsive colorbar.
        if self.chart_only {
            let chart_w = self.content_width.max(240.0);
            let chart_h = (self.content_height - 40.0).max(200.0);
            return div()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.section_gap))
                .child(
                    div()
                        .text_size(px(ds.typography.large_size * s))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(self.title_override.clone().unwrap_or_default()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(render_surface_3d_with_colorbar(
                            surface_view,
                            (chart_w, chart_h),
                            chart_h >= chart_w,
                            display,
                            &theme,
                        )),
                );
        }

        if !interactive_contour {
            let aspect =
                super::frequency_panel::surface_3d_aspect(self.content_width, self.content_height);
            let (standalone_w, standalone_h) = spinorama_dsp::plot_style::fit_aspect_box(
                self.content_width,
                (self.content_height - 80.0).max(200.0),
                aspect,
                200.0,
            );
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(ds.spacing.control_gap))
                .child(
                    div()
                        .w_full()
                        .text_size(px(ds.typography.large_size * s))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(format!(
                            "3D Surface - {}",
                            self.selected_speaker.as_deref().unwrap_or("Unknown")
                        )),
                )
                .when(show_camera_controls, |el| {
                    el.child(div().w_full().child(
                        self.render_camera_controls(directivity_controls::OrbitPlot::Surface, cx),
                    ))
                })
                .child(render_surface_3d_with_colorbar(
                    surface_view,
                    (standalone_w, standalone_h),
                    self.content_height > self.content_width,
                    display,
                    &theme,
                ));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(ds.spacing.control_gap))
            .when(show_camera_controls, |el| {
                el.child(self.render_camera_controls(directivity_controls::OrbitPlot::Surface, cx))
            })
            .child(surface_view)
    }
}

pub(super) fn surface_frame_points(mesh_x: [f32; 2]) -> impl Iterator<Item = [f32; 3]> {
    // The Cartesian renderer uses x/z in [-1, 1] and y in [-0.5, 0.5].
    // Ticks extend 0.15 units past the grid. Titles project a little farther out.
    const TICK_EDGE: f32 = 1.12;
    const TITLE_EDGE: f32 = 1.24;
    const ANGLE_TITLE_EDGE: f32 = 1.18;
    let left = mesh_x[0].min(-TICK_EDGE);
    let right = mesh_x[1].max(TICK_EDGE);
    let corners = [left, right].into_iter().flat_map(|x| {
        [-0.5, 0.5]
            .into_iter()
            .flat_map(move |y| [-TICK_EDGE, TICK_EDGE].into_iter().map(move |z| [x, y, z]))
    });
    let titles = [-1.0, 1.0].into_iter().flat_map(|side| {
        [
            [0.0, -0.5, side * TITLE_EDGE],
            [side * ANGLE_TITLE_EDGE, -0.5, 0.0],
            [side * TITLE_EDGE, 0.0, -TITLE_EDGE],
            [side * TITLE_EDGE, 0.0, TITLE_EDGE],
        ]
    });
    corners.chain(titles)
}

fn fit_surface(
    fit: &directivity_controls::OrbitFit,
    state: &mut Surface3DState,
    viewport: Size<Pixels>,
    mesh_x: [f32; 2],
    text_scale: f32,
) {
    let width = f32::from(viewport.width);
    let height = f32::from(viewport.height);
    if width <= 0.0 || height <= 0.0 {
        return;
    }

    // Fit the reset pose. When the viewport changes, OrbitFit preserves the
    // user's current orientation and zoom relative to this baseline.
    let mut default_controls = state.controls.clone();
    default_controls.reset();
    let mut camera = state.camera.clone();
    default_controls.update_camera(&mut camera);
    let (right, up) = camera.billboard_axes();
    let toward_camera = -camera.forward();
    let [target_x, target_y, target_z] = camera.target.to_array();

    // A centered axis title needs about half its width beyond its anchor.
    const LABEL_GUTTER: f32 = 12.0;
    let gutter = (LABEL_GUTTER * text_scale).min(width.min(height) * 0.2);
    let slope_per_pixel = (camera.fov / 2.0).tan() / height;
    let horizontal = slope_per_pixel * (width - 2.0 * gutter);
    let vertical = slope_per_pixel * (height - 2.0 * gutter);
    // Perspective divides each coordinate by its depth. Solve that bound
    // for camera distance at each point and keep the largest requirement.
    let distance = surface_frame_points(mesh_x)
        .map(|[x, y, z]| {
            let offset = [x - target_x, y - target_y, z - target_z].into();
            let depth = (right.dot(offset).abs() / horizontal)
                .max(up.dot(offset).abs() / vertical)
                .max(camera.near);
            toward_camera.dot(offset) + depth
        })
        .fold(state.controls.min_distance, f32::max)
        .min(state.controls.max_distance);
    fit.fit(state, distance);
}

pub(super) fn contour_surface_data(
    contour_data: &ContourPlotData,
    axes: Option<contour_views::ContourAxes>,
) -> Surface3DData {
    let freq_values = contour_data.freq.clone();
    let angle_values = contour_data.angles.clone();
    let spl_values = &contour_data.spl;
    let freq_count = contour_data.freq_count;
    let angle_count = contour_data.angle_count;

    // Reshape SPL values into 2D grid [angle][freq]
    let mut z_values = Vec::with_capacity(angle_count);
    for i in 0..angle_count {
        let start = i * freq_count;
        let end = start + freq_count;
        if end <= spl_values.len() {
            z_values.push(
                spl_values[start..end]
                    .iter()
                    .map(|&value| {
                        if value.is_finite() {
                            value.clamp(CONTOUR_SPL_RANGE.0, CONTOUR_SPL_RANGE.1)
                        } else {
                            f64::NAN
                        }
                    })
                    .collect(),
            );
        } else {
            z_values.push(vec![f64::NAN; freq_count]);
        }
    }

    let data = Surface3DData::from_grid(freq_values, angle_values, z_values)
        .with_log_x(true)
        .with_x_label("Frequency (Hz)")
        .with_y_label("Angle (deg)")
        .with_z_label("SPL (dB)")
        .with_z_range(CONTOUR_SPL_RANGE.0, CONTOUR_SPL_RANGE.1);
    if let Some(axes) = axes {
        let (lo, hi) = axes.log_frequency;
        let angles = if axes.angle.0 >= 0.0 && axes.angle.1 > 180.0 {
            [0.0, 90.0, 270.0, 360.0]
        } else {
            [-180.0, -90.0, 90.0, 180.0]
        };
        // Keep projected tick labels clear of the axis titles on short screens.
        data.with_x_range(lo.exp(), hi.exp())
            .with_y_range(axes.angle.0, axes.angle.1)
            .with_x_label("Hz")
            .with_y_label("Angle")
            .with_z_label("dB SPL")
            .with_x_ticks(
                [100.0_f64, 1000.0, 10_000.0]
                    .into_iter()
                    .filter(|frequency| (lo..=hi).contains(&frequency.ln()))
                    .collect(),
            )
            .with_y_ticks(
                angles
                    .into_iter()
                    .filter(|angle| (axes.angle.0..=axes.angle.1).contains(angle))
                    .collect(),
            )
            .with_z_ticks(vec![-27.0, 0.0])
    } else {
        data.with_x_range(100.0, 20000.0)
            .with_x_ticks(vec![
                100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
            ])
            .with_y_ticks(vec![-180.0, -120.0, -60.0, 0.0, 60.0, 120.0, 180.0])
            .with_z_ticks(vec![-30.0, -20.0, -10.0, 0.0, 3.0])
    }
}

#[cfg(test)]
mod surface_3d_colorbar_tests {
    use super::surface_3d_side_colorbar;

    #[test]
    fn vertical_phone_places_3d_colorbar_below_and_wide_desktop_places_it_on_right() {
        // Portrait phone gallery card or vertical viewport -> horizontal bar underneath.
        assert!(!surface_3d_side_colorbar(390.0, 310.0, true));
        assert!(!surface_3d_side_colorbar(540.0, 340.0, true));
        assert!(!surface_3d_side_colorbar(420.0, 420.0, false));
        // Wide landscape desktop card / side-by-side compare pane -> slim vertical bar on the right.
        assert!(surface_3d_side_colorbar(440.0, 320.0, false));
        assert!(surface_3d_side_colorbar(560.0, 350.0, false));
        assert!(surface_3d_side_colorbar(960.0, 540.0, false));
    }
}
