impl SpinoramaApp {
    /// Render contour plot from directivity data (old format, typically -60 to +60 range)
    ///
    /// Uses the same bilinearly resampled raster as the SPL contour
    /// and published pictures; marching-squares isolines/bands are
    /// not used (they connect segments across gaps where the line
    /// should break).
    fn render_contour_from_directivity(
        &self,
        title: &str,
        _render_mode: ContourRenderMode,
        colormap: Colormap,
        ds: &DesignSystem,
        theme: &Theme,
    ) -> Option<Div> {
        let axis_theme = ChartTheme::from_theme(theme);

        let directivity = self.directivity_data.as_ref()?;
        let curves = &directivity.horizontal;

        if curves.is_empty() {
            return None;
        }

        // Get frequency points from first curve (assume all curves have same freq points)
        let all_freq_points = &curves[0].freq;

        // Filter frequencies to >= 100Hz
        let freq_start_idx = all_freq_points
            .iter()
            .position(|&f| f >= 100.0)
            .unwrap_or(0);
        let freq_points: Vec<f64> = all_freq_points
            .iter()
            .skip(freq_start_idx)
            .copied()
            .collect();
        let freq_count = freq_points.len();

        // Get angles from curves
        let angles: Vec<f64> = curves.iter().map(|c| c.angle).collect();
        let angle_count = angles.len();

        let angle_min = angles.iter().copied().fold(f64::INFINITY, f64::min);
        let angle_max = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);

        if freq_count == 0 || angle_count == 0 {
            return None;
        }

        // Create grid values (angle x frequency), filtered to >= 100Hz
        let mut grid_values: Vec<f64> = Vec::with_capacity(angle_count * freq_count);
        let mut spl_min = f64::INFINITY;
        let mut spl_max = f64::NEG_INFINITY;

        for curve in curves {
            for &spl in curve.spl.iter().skip(freq_start_idx) {
                grid_values.push(spl);
                if spl < spl_min {
                    spl_min = spl;
                }
                if spl > spl_max {
                    spl_max = spl;
                }
            }
        }

        let log_freq_values: Vec<f64> = freq_points.iter().map(|f| f.ln()).collect();
        let log_freq_min = 100.0_f64.ln();
        let log_freq_max = 20000.0_f64.ln();

        let nx = ((self.content_width / 2.0) as usize).clamp(freq_count, 900);
        let ny = ((self.content_height / 2.0) as usize).clamp(angle_count, 450);
        let heatmap_data = Some(directivity_heatmap_data(
            &log_freq_values,
            &angles,
            &grid_values,
            nx,
            ny,
        ));

        let chart_width = self.content_width;
        let chart_height = (chart_width * 0.625).min(self.content_height * 0.6);
        let font_scale = (chart_width / 800.0).clamp(0.7, 1.2);
        let label_sz = (10.0 * font_scale).round();
        let title_sz = (12.0 * font_scale).round();

        let freq_scale = LinearScale::new()
            .domain(log_freq_min, log_freq_max)
            .range(0.0, f64::from(chart_width));

        let angle_scale = LinearScale::new()
            .domain(angle_min, angle_max)
            .range(0.0, f64::from(chart_height));

        let color_scale = colormap.color_scale();
        let contour_config = ContourConfig::new()
            .stroke_width(0.0)
            .fill(true)
            .fill_opacity(1.0)
            .stroke_opacity(0.0)
            .color_scale(color_scale);

        let freq_ticks: Vec<f64> = vec![
            100.0_f64.ln(),
            200.0_f64.ln(),
            500.0_f64.ln(),
            1000.0_f64.ln(),
            2000.0_f64.ln(),
            5000.0_f64.ln(),
            10000.0_f64.ln(),
            20000.0_f64.ln(),
        ];

        // The bottom axis is offset by exactly this config's
        // rendered width; a hard-coded spacer drifts the frequency
        // ticks sideways against the field.
        let angle_axis_config = AxisConfig::left()
            .with_ticks(9)
            .with_formatter(|v| format!("{v:.0}°"))
            .with_title("Angle")
            .with_label_font_size(label_sz)
            .with_title_font_size(title_sz);

        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.section_gap))
                .child(
                    div()
                        .text_size(px(ds.typography.large_size * font_scale))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .child(render_axis(
                                    &angle_scale,
                                    &angle_axis_config,
                                    chart_height,
                                    &axis_theme,
                                ))
                                .child(
                                    div()
                                        .w(px(chart_width))
                                        .h(px(chart_height))
                                        .relative()
                                        .bg(theme.surface)
                                        // Resampled raster - uses quads, no anti-aliasing gaps
                                        .when_some(heatmap_data.clone(), |el, data| {
                                            el.child(render_heatmap(
                                                data,
                                                &freq_scale,
                                                &angle_scale,
                                                &contour_config,
                                            ))
                                        })
                                        // Grid on top of the raster field
                                        .child(render_grid(
                                            &freq_scale,
                                            &angle_scale,
                                            &GridConfig::with_lines()
                                                .with_vertical_values(freq_ticks.clone()),
                                            chart_width,
                                            chart_height,
                                            &axis_theme,
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .child(div().w(px(angle_axis_config.total_size())))
                                .child(render_axis(
                                    &freq_scale,
                                    &AxisConfig::bottom()
                                        .with_tick_values(freq_ticks)
                                        .with_formatter(|log_f| {
                                            let f = log_f.exp();
                                            if f >= 1000.0 {
                                                format!("{:.0}k", f / 1000.0)
                                            } else {
                                                format!("{f:.0}")
                                            }
                                        })
                                        .with_title("Frequency (Hz)")
                                        .with_label_font_size(label_sz)
                                        .with_title_font_size(title_sz),
                                    chart_width,
                                    &axis_theme,
                                )),
                        ),
                )
                // Color legend
                .child({
                    let font_config = GlyphTextConfig::horizontal(
                        (10.0 * font_scale).round(),
                        Hsla::from(theme.text_primary),
                    );
                    div()
                        .flex()
                        .items_center()
                        .gap(px(ds.spacing.section_gap))
                        .py(px(ds.spacing.control_padding_y))
                        .bg(theme.muted)
                        .rounded(px(ds.corners.md))
                        .child(render_glyph_text(
                            &format!("{spl_min:.0} dB"),
                            &font_config,
                        ))
                        .children((0..15).map(|i| {
                            let t = f64::from(i) / 14.0;
                            let color = colormap.color_scale()(t);
                            let (r, g, b) = (
                                (color.r * 255.0) as u32,
                                (color.g * 255.0) as u32,
                                (color.b * 255.0) as u32,
                            );
                            div()
                                .w(px(15.0))
                                .h(px(15.0))
                                .bg(rgb((r << 16) | (g << 8) | b))
                        }))
                        .child(render_glyph_text(
                            &format!("{spl_max:.0} dB"),
                            &font_config,
                        ))
                }),
        )
    }
}

fn directivity_heatmap_data(
    log_freq_values: &[f64],
    angles: &[f64],
    grid_values: &[f64],
    nx: usize,
    ny: usize,
) -> HeatmapData {
    let (xs, ys, values) = resample_spl_field(log_freq_values, angles, grid_values, nx, ny);
    HeatmapData::new(xs, ys, values)
}

#[cfg(test)]
mod directivity_contour_smoothing_tests {
    use super::directivity_heatmap_data;

    #[test]
    fn directivity_contour_is_bilinearly_resampled() {
        let data = directivity_heatmap_data(
            &[100.0_f64.ln(), 20_000.0_f64.ln()],
            &[-90.0, 90.0],
            &[0.0, 10.0, 20.0, 30.0],
            3,
            3,
        );

        assert_eq!((data.width, data.height), (3, 3));
        assert_eq!(data.get(1, 1), Some(15.0));
    }
}
