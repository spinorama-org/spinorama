impl SpinoramaApp {
    fn render_contour_plot(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let has_contour_data = self.contour_data.is_some();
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

        let speaker_name = self.selected_speaker.as_deref().unwrap_or("Unknown");
        let spl_mode = self.contour_mode_spl;
        let directivity_mode = self.contour_mode_directivity;

        // Pre-render the contour plots (render mode and colormap
        // are chosen in the Display options bar)
        let colormap = self.contour_colormap;
        let chart_only = self.chart_only;
        // Static images carry the full payload title as heading; the
        // inner subtitle would duplicate it.
        let spl_contour_title = if chart_only {
            String::new()
        } else {
            format!("SPL {} Contour (Full 360°)", self.contour_plane_label)
        };
        let spl_contour = self.render_contour_from_contour_data(
            &spl_contour_title,
            spl_mode,
            colormap,
            &ds,
            &theme,
        );
        let directivity_contour = self.render_contour_from_directivity(
            "Directivity Contour (SPL Horizontal)",
            directivity_mode,
            colormap,
            &ds,
            &theme,
        );

        div()
            .flex()
            .flex_col()
            .gap(px(ds.spacing.section_gap * 2.0))
            .child(
                div()
                    .text_size(px(ds.typography.large_size * s))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child(self.title_override.clone().unwrap_or_else(|| {
                        format!("{} Contour Plots - {speaker_name}", self.contour_plane_label)
                    })),
            )
            // SPL Horizontal Contour (new format, -180 to +180)
            .when_some(spl_contour, |el, contour_div| el.child(contour_div))
            // Directivity-based contour (old format, typically -60 to +60)
            .when_some(directivity_contour, |el, contour_div| {
                el.child(contour_div)
            })
    }
}
