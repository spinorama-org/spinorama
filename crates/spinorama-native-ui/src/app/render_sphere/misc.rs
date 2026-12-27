use super::super::contour_views::{CONTOUR_BAND_COUNT, ContourColors};
use super::super::directivity_controls::{
    OrbitFit, OrbitPlot, bind_orbit_surface, pan_orbit, wheel_pixel_delta,
};
use super::super::{
    CONTOUR_SPL_RANGE, ColorbarColors, ColorbarLayout, SpinoramaApp, Surface3DConfigKey,
    render_contour_colorbar, watch_surface,
};
use crate::api::{DirectivityCurve, DirectivityData};
use crate::render::plot_text::paint_chart_text_at;
use crate::utils::get_angle_range;
use d3rs::gpu3d::{
    Surface3DConfig, Surface3DElement, Surface3DState, SurfaceData as Surface3DData,
    SurfacePlotType,
};
use d3rs::text::{
    GlyphTextConfig, HorizontalTextAnchor, VerticalTextAnchor, measure_glyph_text_width,
};
use gpui::prelude::FluentBuilder;
use gpui::*;
use gpui_design::DesignExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};

// The equator supplies 0°. The two 180° endpoints share one tick.
const AZIMUTH_TICKS: [(f32, &str); 4] =
    [(-90.0, "−90°"), (0.0, "0°"), (90.0, "90°"), (180.0, "180°")];
const ELEVATION_TICKS: [(f32, &str); 2] = [(-45.0, "−45°"), (45.0, "45°")];
const AZIMUTH_TICK_LENGTH: f32 = 0.15;
const ELEVATION_TICK_LENGTH: f32 = 0.1;

fn fit_globe(fit: &OrbitFit, state: &mut Surface3DState, viewport: Size<Pixels>, label_size: f32) {
    let width = f32::from(viewport.width);
    let height = f32::from(viewport.height);
    let side = width.min(height);
    if side <= 0.0 {
        return;
    }

    const LABEL_RADIUS: f32 = 1.0 + 1.5 * AZIMUTH_TICK_LENGTH;
    // Leave space for the text extending beyond each anchor.
    let gutter = (2.0 * label_size).min(side * 0.18);
    let usable_side = side - 2.0 * gutter;
    let half_angle = ((state.camera.fov / 2.0).tan() * usable_side / height).atan();
    let distance = (LABEL_RADIUS / half_angle.sin())
        .clamp(state.controls.min_distance, state.controls.max_distance);
    fit.fit(state, distance);
}

fn paint_globe_axes(
    bounds: Bounds<Pixels>,
    state: &Surface3DState,
    text: &GlyphTextConfig,
    window: &mut Window,
    cx: &mut App,
) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let azimuth = AZIMUTH_TICKS.map(|(angle, label)| {
        let (sin, cos) = angle.to_radians().sin_cos();
        ([sin, 0.0, cos], AZIMUTH_TICK_LENGTH, label)
    });
    let elevation = ELEVATION_TICKS.map(|(angle, label)| {
        let (sin, cos) = angle.to_radians().sin_cos();
        ([0.0, sin, cos], ELEVATION_TICK_LENGTH, label)
    });
    for ([x, y, z], length, label) in azimuth.into_iter().chain(elevation) {
        let project = |radius| {
            state
                .camera
                .project_to_screen([x * radius, y * radius, z * radius].into(), width, height)
                .map(|p| bounds.origin + point(px(p.x), px(p.y)))
        };
        let (Some(start), Some(end)) = (project(1.0), project(1.0 + length)) else {
            continue;
        };
        let mut path = PathBuilder::stroke(px(1.0));
        path.move_to(start);
        path.line_to(end);
        if let Ok(path) = path.build() {
            window.paint_path(path, text.color);
        }
        let dx = f32::from(end.x - start.x);
        let dy = f32::from(end.y - start.y);
        let span = dx.hypot(dy);
        let (ux, uy) = if span > 0.1 {
            (dx / span, dy / span)
        } else {
            (0.0, 1.0)
        };
        let half_width = measure_glyph_text_width(label, text.font_size) / 2.0;
        let half_height = text.font_size / 2.0;
        if width <= 2.0 * half_width || height <= 2.0 * half_height {
            continue;
        }
        // Keep the label's nearest edge three pixels beyond the projected tick.
        let gap = 3.0 + half_width * ux.abs() + half_height * uy.abs();
        let x = (f32::from(end.x) + ux * gap).clamp(
            f32::from(bounds.left()) + half_width,
            f32::from(bounds.right()) - half_width,
        );
        let y = (f32::from(end.y) + uy * gap).clamp(
            f32::from(bounds.top()) + half_height,
            f32::from(bounds.bottom()) - half_height,
        );
        paint_chart_text_at(
            window,
            cx,
            label,
            x,
            y,
            text,
            HorizontalTextAnchor::Middle,
            VerticalTextAnchor::Middle,
        );
    }
}

/// Interpolate SPL at a given frequency from a directivity curve.
/// Uses binary search (`partition_point`) with logarithmic frequency
/// interpolation when `f0 > 0.0`.
fn interpolate_spl_at_freq(freq: &[f64], spl: &[f64], target_freq: f64) -> f64 {
    let n = freq.len().min(spl.len());
    if n == 0 {
        return 0.0;
    }
    if n == 1 || target_freq <= freq[0] {
        return spl[0];
    }
    if target_freq >= freq[n - 1] {
        return spl[n - 1];
    }

    let hi = freq[..n].partition_point(|&f| f < target_freq);
    if hi < n && freq[hi] == target_freq {
        return spl[hi];
    }
    let lo = hi.saturating_sub(1).min(n - 2);
    let f0 = freq[lo];
    let f1 = freq[lo + 1];
    let t = if f0 > 0.0 && f1 > f0 && target_freq > 0.0 {
        ((target_freq.ln() - f0.ln()) / (f1.ln() - f0.ln())).clamp(0.0, 1.0)
    } else {
        let span = f1 - f0;
        if span == 0.0 {
            0.0
        } else {
            ((target_freq - f0) / span).clamp(0.0, 1.0)
        }
    };
    spl[lo] * (1.0 - t) + spl[lo + 1] * t
}

fn sample_plane(curves: &[DirectivityCurve], target_freq: f64) -> Vec<(f64, f64)> {
    let mut angle_spl: Vec<_> = curves
        .iter()
        .map(|c| {
            let spl = interpolate_spl_at_freq(
                c.freq.as_slice().unwrap_or(&[]),
                c.spl.as_slice().unwrap_or(&[]),
                target_freq,
            );
            (c.angle, spl)
        })
        .collect();

    angle_spl.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    angle_spl
}

/// Interpolate SPL at `angle` from a sorted `(angle, spl)` profile using binary search.
fn interpolate_spl_at_angle(angle_spl: &[(f64, f64)], angle: f64) -> f64 {
    if angle_spl.is_empty() {
        return 0.0;
    }
    let n = angle_spl.len();
    if n == 1 || angle <= angle_spl[0].0 {
        return angle_spl[0].1;
    }
    if angle >= angle_spl[n - 1].0 {
        return angle_spl[n - 1].1;
    }
    let hi = angle_spl.partition_point(|&(a, _)| a < angle);
    if hi < n && angle_spl[hi].0 == angle {
        return angle_spl[hi].1;
    }
    let lo = hi.saturating_sub(1).min(n - 2);
    let (a0, spl0) = angle_spl[lo];
    let (a1, spl1) = angle_spl[lo + 1];
    let span = a1 - a0;
    let t = if span == 0.0 {
        0.0
    } else {
        ((angle - a0) / span).clamp(0.0, 1.0)
    };
    spl0 * (1.0 - t) + spl1 * t
}

fn globe_data(
    directivity: &DirectivityData,
    frequency: f64,
    (h_min, h_max): (f64, f64),
    (v_min, v_max): (f64, f64),
    chart_only: bool,
    normalized: bool,
) -> Surface3DData {
    let horizontal = sample_plane(&directivity.horizontal, frequency);
    let vertical = sample_plane(&directivity.vertical, frequency);
    let mut on_axis = interpolate_spl_at_angle(&horizontal, 0.0);
    if normalized {
        on_axis += interpolate_spl_at_angle(&vertical, 0.0);
    }

    // Sample the full sphere every 5°, using the nearest measured value beyond each plane.
    let azimuth: Vec<_> = (-180..=180).step_by(5).map(f64::from).collect();
    let elevation: Vec<_> = (-90..=90).step_by(5).map(f64::from).collect();
    let elevation_spl: Vec<_> = elevation
        .iter()
        .map(|&angle| interpolate_spl_at_angle(&vertical, angle.clamp(v_min, v_max)))
        .collect();

    // The separable estimate adds the two plane readings and subtracts the on-axis reference.
    let spl = azimuth
        .iter()
        .map(|&angle| {
            let reading = interpolate_spl_at_angle(&horizontal, angle.clamp(h_min, h_max));
            elevation_spl
                .iter()
                .map(|&value| reading + value - on_axis)
                .collect()
        })
        .collect();

    let axis_ticks = |ticks: &[(f32, &str)]| {
        if chart_only {
            ticks.iter().map(|(value, _)| f64::from(*value)).collect()
        } else {
            Vec::new()
        }
    };
    Surface3DData::from_grid(elevation, azimuth, spl)
        .with_log_x(false)
        .with_x_label("Elevation (°)")
        .with_x_range(-90.0, 90.0)
        .with_x_ticks(axis_ticks(&ELEVATION_TICKS))
        .with_y_label("Azimuth (°)")
        .with_y_range(-180.0, 180.0)
        .with_y_ticks(axis_ticks(&AZIMUTH_TICKS))
        .with_z_label("SPL (dB)")
        .with_z_range(CONTOUR_SPL_RANGE.0, CONTOUR_SPL_RANGE.1)
        .with_z_ticks(vec![-30.0, -20.0, -10.0, 0.0, 3.0])
}

impl SpinoramaApp {
    fn render_globe_frequency(
        &self,
        frequency: f64,
        range: Option<(f64, f64)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let scale = self.speaker_display().text_size.scale();
        let step_button = |id, text, label, up, enabled, cx: &mut Context<Self>| {
            let button = Button::new(id, text)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary);
            if enabled {
                Self::plot_control(id, button, label, cx, move |app| {
                    app.step_globe_frequency(up)
                })
            } else {
                div()
                    .id(format!("{id}-area"))
                    .debug_selector(move || id.into())
                    .child(button.disabled(true).aria_label(label))
            }
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(step_button(
                "globe-frequency-down",
                "− Hz",
                "Lower estimate frequency",
                false,
                range.is_some_and(|(low, _)| frequency > low),
                cx,
            ))
            .child(
                div()
                    .id("globe-frequency-reading")
                    .debug_selector(|| "globe-frequency-reading".into())
                    .role(Role::Group)
                    .aria_label(format!("Estimate frequency {frequency:.1} hertz"))
                    .text_size(px(ds.typography.base_size * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(format!("{frequency:.1} Hz")),
            )
            .child(step_button(
                "globe-frequency-up",
                "+ Hz",
                "Raise estimate frequency",
                true,
                range.is_some_and(|(_, high)| frequency < high),
                cx,
            ))
    }

    /// Render 3D Sphere plot - SPL of a single frequency mapped to color.
    /// Uses both horizontal and vertical directivity data to interpolate
    /// SPL values across the entire sphere.
    pub fn render_sphere_plot(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let Some(ref directivity) = self.directivity_data else {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child("No directivity data available for this speaker."),
            );
        };

        // Check we have both horizontal and vertical data
        if directivity.horizontal.is_empty() || directivity.vertical.is_empty() {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child(
                        "Both horizontal and vertical directivity data required for sphere plot.",
                    ),
            );
        }

        // Get frequency values from the first horizontal curve
        let freq_values = directivity.horizontal[0].freq.as_slice().unwrap_or(&[]);
        let freq_count = freq_values.len();

        if freq_count == 0 {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child("No frequency data available."),
            );
        }

        // Ensure frequency index is valid
        if self.sphere_freq_idx >= freq_count {
            self.sphere_freq_idx = freq_count.saturating_sub(1);
        }
        let linked_frequency = self.globe_inspection_frequency();
        let current_freq = linked_frequency.unwrap_or(freq_values[self.sphere_freq_idx]);
        let frequency_range = linked_frequency.and_then(|_| self.globe_frequency_range());
        if linked_frequency.is_some()
            && !frequency_range.is_some_and(|(low, high)| (low..=high).contains(&current_freq))
        {
            let reason = frequency_range.map_or_else(
                || "The two measured planes have no common frequency range.".to_string(),
                |(low, high)| format!("Both measured planes cover {low:.1} to {high:.1} Hz."),
            );
            return div()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .child(self.render_globe_frequency(current_freq, frequency_range, cx))
                .child(
                    div()
                        .id("globe-estimate-unavailable")
                        .debug_selector(|| "globe-estimate-unavailable".into())
                        .role(Role::Group)
                        .aria_label(format!("No 3D estimate at this frequency. {reason}"))
                        .text_size(px(
                            ds.typography.base_size * self.speaker_display().text_size.scale()
                        ))
                        .text_color(theme.text_primary)
                        .child(format!("No 3D estimate at this frequency. {reason}")),
                );
        }
        let normalized =
            self.is_generic_section() && self.current_graph().measurement.ends_with(" Normalized");

        let horizontal = get_angle_range(directivity, true);
        let vertical = get_angle_range(directivity, false);
        let display = self.speaker_display();
        let label_size = 11.0 * display.text_size.scale();
        let colors = ContourColors {
            palette: display.contour_palette,
            bands: display.contour_bands,
        };
        let colormap = display.contour_palette.surface_colormap();
        let orbit = if self.chart_only {
            self.surface_state.clone()
        } else {
            self.sphere_state.clone()
        };

        let color_bands = if colors.bands { CONTOUR_BAND_COUNT } else { 0 };
        let config_key = Surface3DConfigKey {
            colormap: colors.palette,
            color_bands,
            wireframe: self.surface_wireframe,
            background_rgb_bits: [
                theme.surface.r.to_bits(),
                theme.surface.g.to_bits(),
                theme.surface.b.to_bits(),
            ],
            opacity_bits: self.surface_opacity.to_bits(),
            isolines: self.surface_isolines,
            show_grid: false,
            axis_text_scale_bits: 1.0_f32.to_bits(),
            show_colorbar: self.chart_only,
            billboard_labels: false,
            spherical: true,
            camera_bits: [0; 3],
        };
        let build_config = || {
            Surface3DConfig::new()
                .colormap(colormap)
                .color_bands(color_bands)
                .wireframe(self.surface_wireframe)
                .background_color(theme.surface.r, theme.surface.g, theme.surface.b)
                .opacity(self.surface_opacity)
                .isolines(self.surface_isolines)
                .show_colorbar(self.chart_only)
                .plot_type(SurfacePlotType::Spherical)
        };

        let revision = (
            self.contour_data_revision,
            current_freq.to_bits(),
            normalized,
        );
        let sample_data = || {
            globe_data(
                directivity,
                current_freq,
                horizontal,
                vertical,
                self.chart_only,
                normalized,
            )
        };
        // A retained element keeps its custom draw alive through browser redraws.
        // Gate set_config behind config_key so camera drags skip geometry_cache clears.
        let surface_element = if let Some(element) = self.sphere_element.as_mut() {
            if self.sphere_data_revision != Some(revision) {
                element.set_data(sample_data());
            }
            if self.sphere_config_key != Some(config_key) {
                element.set_config(build_config());
                self.sphere_config_key = Some(config_key);
            }
            element.clone()
        } else {
            let mut element =
                Surface3DElement::new(sample_data(), build_config()).with_state(orbit.clone());
            if linked_frequency.is_some() {
                element = watch_surface(element, cx);
            }
            self.sphere_element = Some(element.clone());
            self.sphere_config_key = Some(config_key);
            element
        };
        self.sphere_data_revision = Some(revision);

        // Colormap / wireframe / isolines / opacity / frequency
        // are chosen in the Display options bar.

        // Frequency display
        let freq_display_text = if current_freq >= 1000.0 {
            format!("{:.1} kHz", current_freq / 1000.0)
        } else {
            format!("{current_freq:.0} Hz")
        };

        // Frequency Overlay on the 3D view
        let freq_overlay = div()
            .absolute()
            .top(px(20.0))
            .right(px(20.0))
            .bg(theme.overlay_bg)
            .text_color(theme.text_on_accent)
            .px(px(ds.spacing.card_padding))
            .py(px(ds.spacing.control_padding_y))
            .rounded(px(ds.corners.md))
            .text_size(px(ds.typography.large_size * s))
            .font_weight(FontWeight::BOLD)
            .child(freq_display_text.clone());

        let surface_view = div()
            .when(!self.chart_only, |el| {
                let orbit = orbit.clone();
                let fit = self.sphere_fit.clone();
                el.on_children_prepainted(move |bounds, _, _| {
                    if let Some(bounds) = bounds.first() {
                        fit_globe(&fit, &mut orbit.borrow_mut(), bounds.size, label_size);
                    }
                })
            })
            .id("sphere-3d-view")
            .debug_selector(|| "sphere-3d-view".into())
            .when(!self.chart_only, |el| {
                self.bind_orbit_keyboard(OrbitPlot::Globe, el, cx)
                    .overflow_hidden()
            })
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(theme.surface)
            .relative()
            .child(surface_element)
            .when(self.chart_only, |el| el.child(freq_overlay))
            .when(!self.chart_only, |el| {
                let label = GlyphTextConfig::horizontal(label_size, theme.text_primary);
                let axes_orbit = orbit.clone();
                el.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| {
                            paint_globe_axes(bounds, &axes_orbit.borrow(), &label, window, cx);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            });
        let surface_view = if self.chart_only {
            surface_view
        } else {
            let (surface_view, viewport_height) = bind_orbit_surface(
                surface_view,
                self.sphere_state.clone(),
                Some(self.directivity_focus.clone()),
                cx,
            );
            surface_view.on_scroll_wheel(cx.listener(
                move |this, event: &ScrollWheelEvent, _, cx| {
                    if this.orbit_touches.is_active() {
                        cx.stop_propagation();
                        return;
                    }
                    if event.modifiers.control {
                        let mut state = this.sphere_state.borrow_mut();
                        let delta = match event.delta {
                            ScrollDelta::Lines(lines) => lines.y * 0.5,
                            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) * 0.01,
                        };
                        state.controls.zoom(delta);
                        state.update_camera();
                        cx.notify();
                        return;
                    }
                    if event.modifiers.shift {
                        let mut state = this.sphere_state.borrow_mut();
                        let (dx, dy) = wheel_pixel_delta(event.delta);
                        pan_orbit(
                            &mut state,
                            Point::default(),
                            point(px(dx), px(dy)),
                            viewport_height.get(),
                        );
                        cx.notify();
                        return;
                    }
                    let delta_y = match event.delta {
                        ScrollDelta::Lines(lines) => lines.y,
                        ScrollDelta::Pixels(pixels) => {
                            let py: f32 = pixels.y.into();
                            if py.abs() > 0.0 { py.signum() } else { 0.0 }
                        }
                    };

                    if delta_y != 0.0 {
                        if this.globe_inspection_frequency().is_some() {
                            this.step_globe_frequency(delta_y > 0.0);
                            cx.notify();
                            return;
                        }
                        let max_idx = freq_count.saturating_sub(1);
                        if delta_y > 0.0 && this.sphere_freq_idx < max_idx {
                            this.sphere_freq_idx += 1;
                        } else if delta_y < 0.0 && this.sphere_freq_idx > 0 {
                            this.sphere_freq_idx -= 1;
                        }
                        cx.notify();
                    }
                },
            ))
        };

        // Headless (chart-only) pictures carry the payload title and
        // no interactive controls.
        if self.chart_only {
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
                .child(surface_view);
        }

        let (h_min, h_max) = horizontal;
        let (v_min, v_max) = vertical;
        let range_info = format!(
            "H: [{h_min:.0}°, {h_max:.0}°]  V: [{v_min:.0}°, {v_max:.0}°]  {freq_count} freq points"
        );
        let gap = px(ds.spacing.control_gap);
        let controls = div()
            .flex_none()
            .flex()
            .gap(gap)
            .child(if linked_frequency.is_some() {
                self.render_globe_frequency(current_freq, frequency_range, cx)
            } else {
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(freq_display_text)
            })
            .child(
                div()
                    .text_size(px(ds.typography.small_size * s))
                    .text_color(theme.text_muted)
                    .child(range_info),
            )
            .child(self.render_camera_controls(OrbitPlot::Globe, cx));
        // In short, wide windows, keep inspection controls beside the globe.
        // Reserve at least as much width for the scene as for the controls.
        const CONTROLS_WIDTH: f32 = 260.0;
        let side_controls = self.compact_contour_views()
            && self.content_width >= CONTROLS_WIDTH * 2.0 + ds.spacing.control_gap;
        let scale_width = if side_controls {
            self.content_width - CONTROLS_WIDTH - ds.spacing.control_gap
        } else {
            self.content_width
        };
        let colorbar = display.colorbar.then(|| {
            div()
                .id("sphere-colorbar")
                .debug_selector(|| "sphere-colorbar".into())
                .role(Role::Group)
                .aria_label(if normalized {
                    "Relative SPL color scale, minus 30 to plus 3 decibels"
                } else {
                    "SPL color scale, minus 30 to plus 3 decibels"
                })
                .flex_none()
                .child(render_contour_colorbar(
                    ColorbarLayout::new(
                        display,
                        scale_width,
                        (scale_width * 0.65).clamp(32.0, 440.0),
                        label_size,
                        11.0,
                        (!normalized).then_some(ds.spacing.control_gap),
                    ),
                    true,
                    if normalized {
                        ColorbarColors::RelativeContour(colors)
                    } else {
                        ColorbarColors::Contour(colors)
                    },
                    &theme,
                ))
        });
        let layout = div().size_full().flex().gap(gap);
        if side_controls {
            layout
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(surface_view)
                        .children(colorbar),
                )
                .child(controls.flex_col().w(px(CONTROLS_WIDTH)).gap_1())
        } else {
            layout
                .flex_col()
                .child(controls.flex_wrap().items_center())
                .child(surface_view)
                .children(colorbar)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{interpolate_spl_at_angle, interpolate_spl_at_freq};

    #[test]
    fn interpolate_spl_at_freq_uses_log_frequency_space() {
        let freq = [100.0, 1000.0, 10000.0];
        let spl = [80.0, 90.0, 70.0];
        // Geometric midpoint sqrt(100 * 1000) is halfway in log-frequency space.
        let geometric_mid = (100.0_f64 * 1000.0).sqrt();
        assert!((interpolate_spl_at_freq(&freq, &spl, geometric_mid) - 85.0).abs() < 1e-9);
        assert_eq!(interpolate_spl_at_freq(&freq, &spl, 50.0), 80.0);
        assert_eq!(interpolate_spl_at_freq(&freq, &spl, 25000.0), 70.0);
        assert_eq!(interpolate_spl_at_freq(&freq, &spl, 1000.0), 90.0);
    }

    #[test]
    fn interpolate_spl_at_angle_binary_searches_sorted_profile() {
        let profile = [(-90.0, -12.0), (0.0, 0.0), (90.0, -6.0)];
        assert_eq!(interpolate_spl_at_angle(&profile, -120.0), -12.0);
        assert!((interpolate_spl_at_angle(&profile, -45.0) - -6.0).abs() < 1e-9);
        assert_eq!(interpolate_spl_at_angle(&profile, 0.0), 0.0);
        assert!((interpolate_spl_at_angle(&profile, 45.0) - -3.0).abs() < 1e-9);
        assert_eq!(interpolate_spl_at_angle(&profile, 180.0), -6.0);
    }
}
