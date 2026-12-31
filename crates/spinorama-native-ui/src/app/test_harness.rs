//! Shared offline GPUI test builder replacing repeated `cx.set_global` and fixture setup.

use super::navigation::Page;
use super::{LoadState, PlotSection, SpinoramaApp};
use crate::api::{contour_plot_data, extract_cea2034_curves_original, parse_plot};
use crate::catalog::Catalog;
use crate::types::{GRAPH_CATALOG, PlotTextSize};
use gpui::{Edges, Pixels, TestAppContext, VisualTestContext, WindowHandle};
use gpui_design::{DesignSystem, DesignSystemState};
use gpui_ui_kit::theme::{ThemeState, ThemeVariant};

const KEF_CEA2034_FIXTURE: &str = include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json");
const KEF_CONTOUR_FIXTURE: &str = include_str!("../../tests/fixtures/kef-r3-asr-contour.json");

pub(crate) struct TestAppBuilder {
    dark: bool,
    design: Option<DesignSystem>,
    text_size: PlotTextSize,
    safe_area: Option<fn() -> Edges<Pixels>>,
}

impl Default for TestAppBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TestAppBuilder {
    pub(crate) fn new() -> Self {
        Self {
            dark: false,
            design: None,
            text_size: PlotTextSize::Standard,
            safe_area: None,
        }
    }

    pub(crate) fn dark(mut self) -> Self {
        self.dark = true;
        self
    }

    pub(crate) fn large_text(mut self) -> Self {
        self.text_size = PlotTextSize::Large;
        self
    }

    #[allow(dead_code)]
    pub(crate) fn design_system(mut self, design: DesignSystem) -> Self {
        self.design = Some(design);
        self
    }

    #[allow(dead_code)]
    pub(crate) fn safe_area(mut self, provider: fn() -> Edges<Pixels>) -> Self {
        self.safe_area = Some(provider);
        self
    }

    pub(crate) fn build_with<'a>(
        self,
        cx: &'a mut TestAppContext,
        configure: impl FnOnce(&mut SpinoramaApp, &mut gpui::Context<SpinoramaApp>),
    ) -> (WindowHandle<SpinoramaApp>, VisualTestContext) {
        let theme_state = if self.dark {
            ThemeState::with_variant(ThemeVariant::Dark)
        } else {
            ThemeState::new()
        };
        cx.set_global(theme_state);
        let design_state = match self.design {
            Some(system) => DesignSystemState::with_system(system),
            None => DesignSystemState::new(),
        };
        cx.set_global(design_state);
        let safe_area = self.safe_area;
        let text_size = self.text_size;
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            if let Some(provider) = safe_area {
                app = app.with_safe_area(provider);
            }
            app.graph_options.text_size = text_size;
            configure(&mut app, cx);
            app
        });
        let visual = VisualTestContext::from_window(window.into(), cx);
        (window, visual)
    }

    pub(crate) fn speaker_cea2034(
        self,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<SpinoramaApp>, VisualTestContext) {
        self.build_with(cx, |app, _| {
            install_minimal_catalog(app);
            let payload: serde_json::Value =
                serde_json::from_str(KEF_CEA2034_FIXTURE).expect("valid CEA2034 fixture");
            let plot = parse_plot(&payload).expect("parse CEA2034 fixture");
            let curves = extract_cea2034_curves_original(&payload, "asr")
                .expect("extract CEA2034 curves");
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.versions = vec!["asr".into()];
            app.selected_version = Some("asr".into());
            app.versions_load_state = LoadState::Loaded;
            app.current_section = PlotSection::CEA2034;
            app.selected_graph_index = 0;
            app.cea_plot = Some(plot);
            app.cea2034_curves = curves;
            app.data_load_state = LoadState::Loaded;
        })
    }

    pub(crate) fn speaker_contour(
        self,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<SpinoramaApp>, VisualTestContext) {
        self.build_with(cx, |app, _| {
            install_minimal_catalog(app);
            let payload: serde_json::Value =
                serde_json::from_str(KEF_CONTOUR_FIXTURE).expect("valid contour fixture");
            let contour = contour_plot_data(&payload).expect("parse contour fixture");
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.versions = vec!["asr".into()];
            app.selected_version = Some("asr".into());
            app.versions_load_state = LoadState::Loaded;
            app.current_section = PlotSection::FrequencyChart;
            app.selected_graph_index = GRAPH_CATALOG
                .iter()
                .position(|graph| graph.measurement == "SPL Horizontal Contour")
                .expect("SPL Horizontal Contour in catalog");
            app.generic_contour = Some(contour);
            app.generic_load_state = LoadState::Loaded;
        })
    }

    pub(crate) fn browse(
        self,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<SpinoramaApp>, VisualTestContext) {
        self.build_with(cx, |app, _| {
            install_minimal_catalog(app);
            app.page = Page::Browse;
        })
    }
}

pub(crate) fn install_minimal_catalog(app: &mut SpinoramaApp) {
    let raw = serde_json::json!({
        "KEF R3": {
            "brand": "KEF",
            "model": "R3",
            "type": "passive",
            "shape": "bookshelf",
            "default_measurement": "asr",
            "measurements": {
                "asr": {
                    "origin": "ASR",
                    "format": "klippel",
                    "pref_rating": { "pref_score": 6.5 }
                }
            }
        }
    });
    let catalog = Catalog::parse(raw.to_string().as_bytes()).expect("valid minimal catalog");
    app.catalog = Some(catalog);
    app.catalog_load = LoadState::Loaded;
}
