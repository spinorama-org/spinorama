impl SpinoramaApp {
    fn render_cea2034_plot(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let mut colors = cea2034_colors();
        // Static rendering: prefer the trace colors from the source payload
        // so generated images match the site palette (lines and legend).
        for (name, color) in &self.trace_colors {
            if let Some(key) = colors.keys().find(|key| **key == name.as_str()).copied() {
                colors.insert(key, *color);
            }
        }
        // Options-bar palette overrides the view colours (DI curves keep
        // their parent curve's colour, as in `cea2034_colors`).
        let display = self.speaker_display();
        for color in colors.values_mut() {
            *color = crate::render::curve_color(*color, display.palette, &theme);
        }
        for (index, name) in [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
        ]
        .iter()
        .enumerate()
        {
            if let Some(color) = display.palette.color(index)
                && let Some(key) = colors.keys().find(|key| **key == *name).copied()
            {
                colors.insert(key, color);
            }
        }
        for (di, parent) in [
            ("Early Reflections DI", "Early Reflections"),
            ("Sound Power DI", "Sound Power"),
        ] {
            if let (Some(key), Some(color)) = (
                colors.keys().find(|key| **key == di).copied(),
                colors.get(parent).copied(),
            ) {
                colors.insert(key, color);
            }
        }
        // Trend/zone/annotation overlays ride in the full CEA payload;
        // `apply_display_options` has already gated them on the
        // Trend/Zones/Notes toggles.
        let display_plot = self
            .cea_plot
            .as_ref()
            .map(|plot| crate::types::apply_display_options(plot, &display));
        let unmeasured: Vec<_> = display_plot
            .iter()
            .flat_map(|plot| &plot.traces)
            .filter(|trace| trace.visible && !self.chart_only)
            .filter_map(crate::types::GenericTrace::unmeasured_band)
            .collect();
        let overlay_curves = display_plot.as_ref().map_or_else(Vec::new, |plot| {
            cea_overlay_curves(plot, &colors, &self.hidden_cea2034_curves)
        });
        let (mut zone_curves, mut trend_curves): (Vec<PlotCurve>, Vec<PlotCurve>) = overlay_curves
            .into_iter()
            .partition(|curve| curve.fill.is_some());
        // The public demo API serves only the six measured curves, so
        // synthesize the same helpers from the typed curves there.
        if trend_curves.is_empty() && display.trend {
            trend_curves =
                cea_derived_trends(&self.cea2034_curves, &colors, &self.hidden_cea2034_curves);
            for curve in &mut trend_curves {
                curve.stroke_width *= display.line_width.scale();
            }
        }
        if zone_curves.is_empty() && display.zones {
            zone_curves =
                cea_derived_zones(&self.cea2034_curves, &colors, &self.hidden_cea2034_curves);
        }
        let smooth = display.smooth.octaves();
        let curve_name_index = |name: &str| -> usize {
            [
                "On Axis",
                "Listening Window",
                "Early Reflections",
                "Sound Power",
                "Early Reflections DI",
                "Sound Power DI",
            ]
            .iter()
            .position(|known| *known == name)
            .unwrap_or(0)
        };
        let marker_for = |this: &Self, name: &str, index: usize| {
            if let Some(symbol) = this.cea_marker_symbols.get(name) {
                let size = this.cea_marker_sizes.get(name).copied().unwrap_or(7.0);
                Some((*symbol, size))
            } else if display.markers {
                const SYMBOLS: [d3rs::shape::SymbolType; 6] = [
                    d3rs::shape::SymbolType::Circle,
                    d3rs::shape::SymbolType::Square,
                    d3rs::shape::SymbolType::Diamond,
                    d3rs::shape::SymbolType::Triangle,
                    d3rs::shape::SymbolType::Cross,
                    d3rs::shape::SymbolType::Star,
                ];
                Some((SYMBOLS[index % SYMBOLS.len()], 7.0))
            } else {
                None
            }
        };

        let height_fraction = if self.chart_only {
            0.78
        } else if self.page == navigation::Page::Speaker {
            0.72
        } else {
            0.6
        };
        let panel = self.frequency_panel(height_fraction, CEA2034_CURVES.iter().copied(), cx);
        let chart_width = panel.legend.plot_width;
        let chart_height = panel.height;

        // Separate DI curves from SPL curves
        let spl_curve_names = [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
        ];
        let di_curve_names = ["Early Reflections DI", "Sound Power DI"];

        // Build PlotCurve list for SPL curves (primary axis), with
        // recommended zones underneath the measured curves.
        let mut plot_curves: Vec<PlotCurve> = zone_curves;
        plot_curves.extend(
            spl_curve_names
                .iter()
                .filter(|&&name| !self.hidden_cea2034_curves.contains(name))
                .filter_map(|&name| {
                    let curve = self.cea2034_curves.get(name)?;
                    let color = colors
                        .get(name)
                        .copied()
                        .unwrap_or(D3Color::rgb(128, 128, 128));
                    let smoothed = crate::types::smooth_octaves_xy(
                        curve.freq.as_slice().unwrap_or(&[]),
                        curve.spl.as_slice().unwrap_or(&[]),
                        smooth,
                    );
                    let points: Vec<LinePoint> = curve
                        .freq
                        .iter()
                        .zip(smoothed.iter())
                        .filter(|&(&f, _)| (20.0..=20000.0).contains(&f))
                        .map(|(&f, &spl)| LinePoint::new(f, spl))
                        .collect();
                    if points.is_empty() {
                        return None;
                    }
                    let mut curve = PlotCurve::new(points, color).name(name);
                    curve.stroke_width *= display.line_width.scale();
                    if let Some((symbol, size)) = marker_for(self, name, curve_name_index(name)) {
                        curve = curve.marker(symbol, size);
                    }
                    Some(curve)
                })
                .collect::<Vec<_>>(),
        );

        // Add DI curves (secondary axis)
        let di_curves: Vec<PlotCurve> = di_curve_names
            .iter()
            .filter(|&&name| !self.hidden_cea2034_curves.contains(name))
            .filter_map(|&name| {
                let curve = self.cea2034_curves.get(name)?;
                let color = colors
                    .get(name)
                    .copied()
                    .unwrap_or(D3Color::rgb(128, 128, 128));
                let smoothed = crate::types::smooth_octaves_xy(
                    curve.freq.as_slice().unwrap_or(&[]),
                    curve.spl.as_slice().unwrap_or(&[]),
                    smooth,
                );
                let points: Vec<LinePoint> = curve
                    .freq
                    .iter()
                    .zip(smoothed.iter())
                    .filter(|&(&f, _)| (20.0..=20000.0).contains(&f))
                    .map(|(&f, &spl)| LinePoint::new(f, spl))
                    .collect();
                if points.is_empty() {
                    return None;
                }
                let mut curve = PlotCurve::new(points, color).name(name).secondary_axis();
                curve.stroke_width *= display.line_width.scale();
                if let Some((symbol, size)) = marker_for(self, name, curve_name_index(name)) {
                    curve = curve.marker(symbol, size);
                }
                Some(curve)
            })
            .collect();
        plot_curves.extend(di_curves);
        plot_curves.extend(trend_curves);

        // Configure secondary axis for DI curves
        // Note: Only include tick values up to 20 for labels (full domain is -5 to 45)
        let secondary_axis = Some(SecondaryAxisConfig {
            domain: self.di_domain,
            title: "DI (dB)",
            tick_values: vec![-5.0, 0.0, 5.0, 10.0, 15.0, 20.0], // Only show labels up to 20
        });

        // Create the chart. Website `splrange` forces the span
        // (top-anchored) unless the user brushed a zoom.
        let mut spl_domain = self.freq_spl_zoom.y_domain();
        if spl_domain == self.freq_spl_zoom.original_y_domain()
            && let Some(span) = display.spl_range.span_db()
        {
            spl_domain = (spl_domain.1 - span, spl_domain.1);
        }
        let mut cea_annotations: Vec<crate::types::Annotation> = if display.annotations {
            display_plot
                .as_ref()
                .map_or_else(Vec::new, |plot| plot.layout.annotations.clone())
        } else {
            Vec::new()
        };
        if cea_annotations.is_empty() && display.annotations {
            // The placement solver is far too slow to rerun per repaint.
            let mut hidden_key: Vec<String> = self.hidden_cea2034_curves.iter().cloned().collect();
            hidden_key.sort();
            let color_key: Vec<D3Color> = [
                "On Axis",
                "Listening Window",
                "Early Reflections",
                "Sound Power",
                "Early Reflections DI",
                "Sound Power DI",
            ]
            .iter()
            .filter_map(|name| colors.get(name).copied())
            .collect();
            let key = (spl_domain, self.di_domain, hidden_key, color_key);
            let cached = self
                .cea_annotation_cache
                .borrow()
                .as_ref()
                .filter(|cache| cache.key == key)
                .map(|cache| cache.annotations.clone());
            cea_annotations = cached.unwrap_or_else(|| {
                let solved = cea_derived_annotations(
                    &self.cea2034_curves,
                    &colors,
                    &self.hidden_cea2034_curves,
                    spl_domain,
                    self.di_domain,
                );
                *self.cea_annotation_cache.borrow_mut() = Some(spinorama_app::CeaAnnotationCache {
                    key,
                    annotations: solved.clone(),
                });
                solved
            });
        }
        let title = self.title_override.clone().unwrap_or_else(|| {
            format!(
                "CEA2034 - {}",
                self.selected_speaker.as_deref().unwrap_or("Unknown")
            )
        });
        let has_notes =
            !self.chart_only && frequency_interaction::has_chart_notes(&cea_annotations);
        let showing_notes = has_notes && self.chart_notes_open();
        let action = has_notes.then(|| {
            Self::chart_notes_button("cea-notes-toggle", showing_notes, cx).into_any_element()
        });
        let header = self.frequency_header(&panel, title, action, showing_notes, cx);
        if self.frequency_values_open() {
            return self.render_frequency_values(
                header,
                plot_curves
                    .iter()
                    .filter(|curve| CEA2034_CURVES.contains(&curve.name.as_str())),
                cx,
            );
        }
        if showing_notes {
            let height = chart_height
                + crate::render::freq_spl_bottom_axis_height(
                    chart_width,
                    self.freq_spl_text_scale(chart_width),
                );
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .child(header)
                .child(Self::render_chart_notes(
                    "cea-notes-list",
                    frequency_interaction::chart_notes(
                        &cea_annotations,
                        ["SPL (dB)", "DI (dB)"],
                        None,
                    ),
                    height,
                    display.text_size.scale(),
                    cx,
                ));
        }
        let chart = render_freq_spl_plot(
            plot_curves,
            &cea_annotations,
            &unmeasured,
            self.freq_spl_zoom.x_domain(), // Frequency domain (zoomed)
            spl_domain,                    // SPL domain (zoomed / splrange)
            self.cea_grid_tickvals.as_ref(),
            secondary_axis,
            chart_width,
            chart_height,
            self.freq_spl_brush
                .current_selection()
                .map(|sel| BrushOverlay { selection: sel }),
            &theme,
            display.grid,
            self.freq_spl_text_scale(chart_width),
            !self.chart_only,
            self.compact_frequency_plot(),
            self.speaker_frequency_cursor(),
        );

        // Wrap with interactive handlers
        let interactive_chart = self.wrap_frequency_chart(chart, cx);

        let legend = display
            .legend
            .then(|| self.render_legend(&colors, &panel.legend, cx));
        self.finish_frequency_panel(panel, header, interactive_chart, legend, &theme, &ds)
    }
}

/// Parent CEA curve for a slope or recommended-zone trace.
fn cea_overlay_parent(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if lower.ends_with(" slope") {
        return match &name[..name.len() - " slope".len()] {
            "On Axis" => Some("On Axis"),
            "Listening Window" => Some("Listening Window"),
            "Early Reflections" => Some("Early Reflections"),
            "Sound Power" => Some("Sound Power"),
            "Early Reflections DI" => Some("Early Reflections DI"),
            "Sound Power DI" => Some("Sound Power DI"),
            _ => None,
        };
    }
    if lower.contains(" spdi ") || lower.ends_with(" spdi zone") {
        Some("Sound Power DI")
    } else if lower.contains(" erdi ") || lower.ends_with(" erdi zone") {
        Some("Early Reflections DI")
    } else if lower.contains(" on ") || lower.ends_with(" on zone") {
        Some("On Axis")
    } else if lower.contains(" lw ") || lower.ends_with(" lw zone") {
        Some("Listening Window")
    } else if lower.contains(" er ") || lower.ends_with(" er zone") {
        Some("Early Reflections")
    } else if lower.contains(" sp ") || lower.ends_with(" sp zone") {
        Some("Sound Power")
    } else {
        None
    }
}

fn cea_overlay_dash(name: Option<&str>) -> Option<StrokeDashArray> {
    match name {
        Some("dash") => Some(StrokeDashArray::Dashed),
        Some("dot") => Some(StrokeDashArray::Dotted),
        Some("dashdot") => Some(StrokeDashArray::DashDot),
        Some("longdash") => Some(StrokeDashArray::Custom(vec![12.0, 4.0])),
        Some("longdashdot") => Some(StrokeDashArray::Custom(vec![12.0, 4.0, 2.0, 4.0])),
        _ => None,
    }
}

/// Log-frequency regression over the 100 Hz–12 kHz slope band,
/// mirroring `smoothness_regression` (mean absolute residual).
fn cea_slope_fit(freq: &[f64], spl: &[f64]) -> Option<(f64, f64, f64, f64, f64, f64)> {
    let pairs: Vec<(f64, f64)> = freq
        .iter()
        .zip(spl)
        .filter(|(f, y)| (100.0..=12_000.0).contains(&**f) && y.is_finite())
        .map(|(&f, &y)| (f, y))
        .collect();
    if pairs.len() < 2 {
        return None;
    }
    let log_f: Vec<f64> = pairs.iter().map(|(f, _)| f.log10()).collect();
    let y_mean = pairs.iter().map(|p| p.1).sum::<f64>() / pairs.len() as f64;
    let x_mean = log_f.iter().sum::<f64>() / log_f.len() as f64;
    let mut ss_xx = 0.0;
    let mut ss_xy = 0.0;
    for i in 0..pairs.len() {
        ss_xx += (log_f[i] - x_mean) * (log_f[i] - x_mean);
        ss_xy += (log_f[i] - x_mean) * (pairs[i].1 - y_mean);
    }
    if ss_xx == 0.0 {
        return None;
    }
    let slope = ss_xy / ss_xx;
    let intercept = y_mean - slope * x_mean;
    let smoothness = pairs
        .iter()
        .zip(&log_f)
        .map(|((_, y), x)| (y - (intercept + slope * x)).abs())
        .sum::<f64>()
        / pairs.len() as f64;
    let first = pairs.first()?.0;
    let last = pairs.last()?.0;
    Some((
        first,
        last,
        intercept + slope * first.log10(),
        intercept + slope * last.log10(),
        slope * 2f64.log10(),
        smoothness,
    ))
}

/// Trend lines derived from the six typed CEA curves, following
/// `cea_overlays::add_overlays`: every curve except On Axis.
fn cea_derived_trends(
    curves: &HashMap<String, Curve>,
    colors: &HashMap<&'static str, D3Color>,
    hidden: &HashSet<String>,
) -> Vec<PlotCurve> {
    [
        "Listening Window",
        "Early Reflections",
        "Sound Power",
        "Early Reflections DI",
        "Sound Power DI",
    ]
    .into_iter()
    .filter(|name| !hidden.contains(*name))
    .filter_map(|name| {
        let curve = curves.get(name)?;
        let (first, last, start, end, _, _) =
            cea_slope_fit(curve.freq.as_slice()?, curve.spl.as_slice()?)?;
        let mut out = PlotCurve::new(
            vec![LinePoint::new(first, start), LinePoint::new(last, end)],
            colors.get(name).copied()?,
        )
        .name(format!("{name} slope"))
        .dash_array(StrokeDashArray::Dashed);
        if name.ends_with(" DI") {
            out = out.secondary_axis();
        }
        Some(out)
    })
    .collect()
}

/// Recommended zones derived from the typed CEA curves:
/// VituixCAD bounds from the On Axis − Sound Power slope spread.
fn cea_derived_zones(
    curves: &HashMap<String, Curve>,
    colors: &HashMap<&'static str, D3Color>,
    hidden: &HashSet<String>,
) -> Vec<PlotCurve> {
    let slope_of = |name: &str| {
        curves
            .get(name)
            .and_then(|c| cea_slope_fit(c.freq.as_slice()?, c.spl.as_slice()?))
            .map_or(0.0, |fit| fit.4)
    };
    let slope_di = (slope_of("On Axis") - slope_of("Sound Power")) * std::f64::consts::LN_2;
    let limited = slope_di.clamp(0.0, 1.2);
    let bounds: [(&str, f64, f64, &str); 4] = [
        ("On Axis", 0.0, 0.4167 * limited - 0.5, "ON"),
        ("Listening Window", 0.3333 * limited - 0.65, 0.0, "LW"),
        (
            "Sound Power",
            -0.2083 * limited - 0.95,
            -0.0833 * limited - 0.80,
            "SP",
        ),
        (
            "Sound Power DI",
            (slope_di + 0.15).min(1.2).mul_add(1.0, -0.3).max(0.0),
            (slope_di + 0.15).min(1.2),
            "SPDI",
        ),
    ];
    bounds
        .into_iter()
        .filter(|(name, ..)| !hidden.contains(*name))
        .filter_map(|(name, min, max, label)| {
            let curve = curves.get(name)?;
            let (first, last, start, _, _, _) =
                cea_slope_fit(curve.freq.as_slice()?, curve.spl.as_slice()?)?;
            let octaves = (last / first).log2();
            let color = colors.get(name).copied()?;
            let mut out = PlotCurve::new(
                vec![
                    LinePoint::new(first, start - 1.0),
                    LinePoint::new(last, start - 1.0 + min * octaves),
                    LinePoint::new(last, start + 1.0 + max * octaves),
                    LinePoint::new(first, start + 1.0),
                    LinePoint::new(first, start - 1.0),
                ],
                color,
            )
            .name(format!("recommended {label} zone"))
            .stroke_width(0.0)
            .fill(color, 0.25);
            if name.ends_with(" DI") {
                out = out.secondary_axis();
            }
            Some(out)
        })
        .collect()
}

/// One slope-annotation request spec: curve, anchor frequency,
/// priority, preferred lanes, direction, secondary axis.
type CeaAnnotationSpec<'a> = (&'a str, f64, i64, &'a [&'a str], &'a str, bool);

/// Slope annotations: placement requests from the typed curves
/// (generator anchors), solved by the shared annotation solver at
/// a nominal 1000x600 plot matching the backend layout stage.
fn cea_derived_annotations(
    curves: &HashMap<String, Curve>,
    colors: &HashMap<&'static str, D3Color>,
    hidden: &HashSet<String>,
    spl_domain: (f64, f64),
    di_domain: (f64, f64),
) -> Vec<crate::types::Annotation> {
    let params: [CeaAnnotationSpec<'_>; 6] = [
        (
            "On Axis",
            2000.0,
            100,
            &["top", "upper", "middle"],
            "above",
            false,
        ),
        (
            "Listening Window",
            16000.0,
            95,
            &["top", "upper", "middle"],
            "above",
            false,
        ),
        (
            "Early Reflections",
            10000.0,
            80,
            &["middle", "upper", "lower"],
            "below",
            false,
        ),
        (
            "Sound Power",
            10000.0,
            75,
            &["upper", "middle", "lower"],
            "below",
            false,
        ),
        (
            "Early Reflections DI",
            10000.0,
            70,
            &["upper", "top", "middle", "lower", "bottom"],
            "below",
            true,
        ),
        (
            "Sound Power DI",
            10000.0,
            65,
            &["upper", "top", "middle", "lower", "bottom"],
            "above",
            true,
        ),
    ];
    let mut requests: Vec<annotations_rust::RawRequest> = Vec::new();
    for (name, initial, priority, lanes, direction, secondary) in params {
        if hidden.contains(name) {
            continue;
        }
        let Some(curve) = curves.get(name) else {
            continue;
        };
        let (Some(freq), Some(spl)) = (curve.freq.as_slice(), curve.spl.as_slice()) else {
            continue;
        };
        let Some((_, _, _, _, slope, smoothness)) = cea_slope_fit(freq, spl) else {
            continue;
        };
        let peak_band = match name {
            "On Axis" => Some((1000.0, 5000.0)),
            "Listening Window" => Some((8000.0, 16000.0)),
            _ => None,
        };
        let peak = peak_band.and_then(|(lo, hi)| {
            freq.iter()
                .zip(spl)
                .filter(|(f, y)| **f >= lo && **f < hi && y.is_finite())
                .reduce(|a, b| if b.1 > a.1 { b } else { a })
        });
        let (anchor_freq, anchor_spl) = if let Some((&f, &y)) = peak {
            (f, y)
        } else {
            let index = freq
                .partition_point(|f| f < &initial)
                .min(spl.len().saturating_sub(1));
            (initial, spl[index])
        };
        if !anchor_spl.is_finite() {
            continue;
        }
        requests.push((
            name.to_string(),
            anchor_freq.log10(),
            anchor_spl,
            if secondary { "y2" } else { "y" }.to_string(),
            format!("{slope:.2} db/oct sm {smoothness:.2}"),
            priority,
            lanes.iter().map(ToString::to_string).collect(),
            Some(direction.to_string()),
        ));
    }
    if requests.is_empty() {
        return Vec::new();
    }
    let (width, height) = (1000.0, 600.0);
    let xr = (20f64.log10(), 20_000f64.log10());
    let x_pixel = |x: f64| (x - xr.0) / (xr.1 - xr.0) * width;
    let y_pixel = |y: f64, secondary: bool| {
        let range = if secondary { di_domain } else { spl_domain };
        (range.1 - y) / (range.1 - range.0) * height
    };
    let placements = annotations_rust::place_annotations(
        requests.clone(),
        width,
        height,
        (0.0, 0.0, 0.0, 0.0),
        xr,
        vec![
            ("y".to_string(), spl_domain.0, spl_domain.1),
            ("y2".to_string(), di_domain.0, di_domain.1),
        ],
        true,
        10.0,
        5.0,
        (0.0, 1.0),
        (0.0, 1.0),
        (1..=4)
            .flat_map(|decade| (1..=9).map(move |m| (f64::from(m) * 10f64.powi(decade)).log10()))
            .filter(|v| *v >= xr.0 && *v <= xr.1)
            .collect(),
        vec![
            (
                "y".to_string(),
                (-45..=5).step_by(5).map(f64::from).collect(),
            ),
            (
                "y2".to_string(),
                (-5..=45).step_by(5).map(f64::from).collect(),
            ),
        ],
        Vec::new(),
        Vec::new(),
        cea_segments(curves, width, height, spl_domain, di_domain),
    );
    let fallback = requests
        .iter()
        .zip(&placements)
        .any(|(r, (center, hidden))| {
            let secondary = r.3 == "y2";
            *hidden
                || center.is_none_or(|c| {
                    (c.0 - x_pixel(r.1)).hypot(c.1 - y_pixel(r.2, secondary)) > 260.0
                })
        });
    requests
        .iter()
        .zip(placements)
        .map(|(r, (center, _))| {
            let secondary = r.3 == "y2";
            let range = if secondary { di_domain } else { spl_domain };
            let size = (r.4.chars().count() as f64 * 10.0 * 0.62 + 12.0, 25.5);
            let center = if fallback {
                let direction = if r.7.as_deref() == Some("above") {
                    -1.0
                } else {
                    1.0
                };
                (
                    x_pixel(r.1) - size.0 / 2.0,
                    y_pixel(r.2, secondary) + direction * (20.0 + size.1 / 2.0),
                )
            } else {
                center.expect("complete placement checked")
            };
            let center = (
                center.0.clamp(size.0 / 2.0, width - size.0 / 2.0),
                center.1.clamp(size.1 / 2.0, height - size.1 / 2.0),
            );
            let color = colors
                .keys()
                .find(|key| **key == r.0.as_str())
                .and_then(|key| colors.get(key).copied());
            crate::types::Annotation {
                text: r.4.clone(),
                x: 10f64.powf(r.1),
                y: r.2,
                label: Some((
                    10f64.powf(xr.0 + center.0 / width * (xr.1 - xr.0)),
                    range.1 - center.1 / height * (range.1 - range.0),
                )),
                secondary_axis: secondary,
                figure_relative: false,
                color,
            }
        })
        .collect()
}

fn cea_segments(
    curves: &HashMap<String, Curve>,
    width: f64,
    height: f64,
    spl_domain: (f64, f64),
    di_domain: (f64, f64),
) -> Vec<(f64, f64, f64, f64, String, Option<String>)> {
    let xr = (20f64.log10(), 20_000f64.log10());
    let mut segments = Vec::new();
    for (name, curve) in curves {
        let (Some(freq), Some(spl)) = (curve.freq.as_slice(), curve.spl.as_slice()) else {
            continue;
        };
        let secondary = name.ends_with(" DI");
        let range = if secondary { di_domain } else { spl_domain };
        let y_pixel = |y: f64| (range.1 - y) / (range.1 - range.0) * height;
        let x_pixel = |f: f64| (f.log10() - xr.0) / (xr.1 - xr.0) * width;
        // Subsampled collision geometry: every fourth sample keeps
        // the solver responsive on each repaint.
        let samples: Vec<_> = freq.iter().zip(spl).collect();
        for run in samples.split(|&(f, y)| *f <= 0.0 || !y.is_finite()) {
            let points = run
                .iter()
                .step_by(4)
                .map(|&(&f, &y)| (x_pixel(f), y_pixel(y)));
            segments.extend(
                points
                    .clone()
                    .zip(points.skip(1))
                    .map(|((x0, y0), (x1, y1))| {
                        (
                            x0,
                            y0,
                            x1,
                            y1,
                            if secondary { "y2" } else { "y" }.to_string(),
                            Some(name.clone()),
                        )
                    }),
            );
        }
    }
    segments
}

/// Trend and recommended-zone traces from an already
/// display-filtered CEA payload, converted to specialised-chart
/// curves in the current CEA colours.
fn cea_overlay_curves(
    plot: &crate::types::PlotData,
    colors: &HashMap<&'static str, D3Color>,
    hidden: &HashSet<String>,
) -> Vec<PlotCurve> {
    let mut zones = Vec::new();
    let mut trends = Vec::new();
    for trace in &plot.traces {
        if !trace.visible || trace.kind != crate::types::TraceKind::Scatter {
            continue;
        }
        let lower = trace.name.to_lowercase();
        let is_zone = crate::types::graph_options::is_zone_trace(&lower);
        let is_trend = crate::types::graph_options::is_trend_trace(&lower);
        if !is_zone && !is_trend {
            continue;
        }
        let parent = cea_overlay_parent(&trace.name);
        if parent.is_some_and(|name| hidden.contains(name)) {
            continue;
        }
        let points: Vec<LinePoint> = trace
            .points()
            .into_iter()
            .filter(|(f, _)| (20.0..=20_000.0).contains(f))
            .map(|(f, y)| LinePoint::new(f, y))
            .collect();
        if points.is_empty() {
            continue;
        }
        let color = parent
            .and_then(|name| colors.get(name).copied())
            .unwrap_or_else(|| trace.fill_color.unwrap_or(trace.color));
        let mut curve = PlotCurve::new(points, color)
            .name(trace.name.clone())
            .stroke_width(if is_zone { 0.0 } else { trace.stroke_width });
        if trace.secondary_axis {
            curve = curve.secondary_axis();
        }
        if is_zone {
            curve = curve.fill(color, trace.opacity);
            zones.push(curve);
        } else {
            if let Some(dash) = cea_overlay_dash(trace.dash.as_deref()) {
                curve = curve.dash_array(dash);
            }
            trends.push(curve);
        }
    }
    zones.extend(trends);
    zones
}
