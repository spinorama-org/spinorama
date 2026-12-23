impl SpinoramaApp {
    fn render_contour_plot(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let has_contour_data = self.active_contour_data().is_some();
        let has_directivity_data = self
            .directivity_data
            .as_ref()
            .is_some_and(|d| !d.horizontal.is_empty());

        if !has_contour_data && !has_directivity_data {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child("No contour data available for this speaker."),
            );
        }

        let _speaker_name = self.selected_speaker.as_deref().unwrap_or("Unknown");
        let directivity_mode = self.contour_mode_directivity;

        // Pre-render the contour plots (render mode and colormap
        // are chosen in the Display options bar)
        let colormap = self.speaker_display().contour_palette;
        let chart_only = self.chart_only;
        let compact = self.compact_contour_plot();
        // Static images carry the full payload title as heading; the
        // inner subtitle would duplicate it.
        let spl_contour_title = if chart_only {
            String::new()
        } else {
            self.picture_measurement().to_owned()
        };
        let spl_contour = self.render_contour_from_contour_data(
            &spl_contour_title,
            colormap,
            &ds,
            &theme,
            None,
        );
        let directivity_contour = if self.is_generic_section() && !chart_only {
            None
        } else {
            self.render_contour_from_directivity(
            "Directivity Contour (SPL Horizontal)",
            directivity_mode,
            colormap,
            &ds,
            &theme,
            )
        };

        if compact && let Some(contour) = spl_contour {
            return contour;
        }

        let (line1, line2) =
            self.speaker_graph_title_lines(&format!("{} Contour", self.contour_plane_label));
        div()
            .flex()
            .flex_col()
            .gap(px(ds.spacing.section_gap * 2.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(ds.typography.large_size * s))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .truncate()
                            .child(line1),
                    )
                    .when_some(line2.filter(|t| !t.is_empty()), |el, meta| {
                        el.child(
                            div()
                                .text_sm()
                                .text_color(theme.text_secondary)
                                .truncate()
                                .child(meta),
                        )
                    }),
            )
            // SPL Horizontal Contour (new format, -180 to +180)
            .when_some(spl_contour, |el, contour_div| el.child(contour_div))
            // Directivity-based contour (old format, typically -60 to +60)
            .when_some(directivity_contour, |el, contour_div| {
                el.child(contour_div)
            })
    }
}
