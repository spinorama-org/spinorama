use super::SpinoramaApp;
use super::catalogs::CatalogFreshness;
use super::navigation::Page;
use super::session::LinkSession;
use super::text_input::with_software_keyboard;
use crate::analytics::View;
use crate::links::{self, Destination, Link, LinkAction};
use crate::types::{GRAPH_CATALOG, GraphRenderer, LoadState};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Input, Spinner, SpinnerSize};
use reqwest::Url;

pub(super) enum Status {
    Pending {
        link: Link,
        session: Option<LinkSession>,
    },
    Failed {
        website: Option<Url>,
        message: String,
        retry: bool,
    },
}

#[derive(Clone, Copy)]
struct HelpTopic {
    title: &'static str,
    explanation: &'static str,
    controls: &'static str,
}

pub(super) struct Links {
    pub(super) status: Option<Status>,
    pub(super) back: Page,
    pub(super) help_back: Page,
    help_topic: Option<HelpTopic>,
    input: String,
    pub(super) copied: Option<String>,
    #[cfg(not(target_family = "wasm"))]
    listener: Option<gpui::Task<()>>,
}

impl Default for Links {
    fn default() -> Self {
        Self {
            status: None,
            back: Page::Browse,
            help_back: Page::Browse,
            help_topic: None,
            input: String::new(),
            copied: None,
            #[cfg(not(target_family = "wasm"))]
            listener: None,
        }
    }
}

impl SpinoramaApp {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn listen_for_website_urls(&mut self, cx: &mut Context<Self>) {
        use crate::open_urls::{self, Launch};

        let mut incoming = open_urls::subscribe();
        self.links.listener = Some(cx.spawn(async move |app, cx| {
            loop {
                if app
                    .update(cx, |app, cx| match open_urls::take() {
                        Some(Launch::Website(url)) => app.open_website_link(&url, cx),
                        #[cfg(any(target_os = "android", target_os = "ios"))]
                        Some(Launch::Session(session)) => app.restore_activity_session(session, cx),
                        None => {}
                    })
                    .is_err()
                {
                    break;
                }
                if incoming.changed().await.is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn open_help(&mut self, cx: &mut Context<Self>) {
        self.record_history();
        self.show_help(None, cx);
    }

    pub(super) fn open_context_help(&mut self, cx: &mut Context<Self>) {
        self.show_help(self.help_topic(), cx);
    }

    fn show_help(&mut self, topic: Option<HelpTopic>, cx: &mut Context<Self>) {
        if self.page != Page::Help {
            self.links.help_back = self.page;
            self.links.help_topic = topic;
            self.page = Page::Help;
            cx.notify();
        }
    }

    pub(super) fn has_context_help(&self) -> bool {
        self.help_topic().is_some()
    }

    fn help_topic(&self) -> Option<HelpTopic> {
        let (title, explanation, controls) = match self.page {
            Page::Speaker => return Some(self.speaker_plot_help()),
            Page::HeadphoneDetail => {
                let (title, explanation) = if self
                    .headphone_graph()
                    .is_some_and(|graph| graph.deviation)
                {
                    (
                        "Read target deviation",
                        "The curve shows how far the response is above or below the named target at each frequency. Zero dB matches the target.",
                    )
                } else {
                    (
                        "Read headphone frequency response",
                        "The curve shows the level measured on a headphone fixture at each frequency. The measurement label identifies the version and reference target.",
                    )
                };
                let controls = if self.headphone_frequency_active() {
                    "Use Inspect to read the curves at one frequency. Open Values to read each curve and its unit."
                } else {
                    "Use Zoom image on a published plot to enlarge the axes and legend."
                };
                (title, explanation, controls)
            }
            Page::Compare => (
                "Read a comparison",
                "Overlay puts both measurements on one chart when available. Paired shows them separately. The Shared axes and Independent axes labels tell you whether the image scales match.",
                "Check the origin and version for A and B. When Difference is available, the chart shows B minus A over the frequencies both curves cover.",
            ),
            Page::Similar => (
                "Find similar speakers",
                "The list shows the published neighbors of the selected reference speaker.",
                "Choose a graph to preview the pair. Open Compare to pick measurement versions and examine them together.",
            ),
            Page::Statistics if self.analysis.statistics_view_title() == View::Value.label() => (
                "Read the Pareto frontier",
                "The frontier traces the best score reached as the price limit rises. The price axis uses the price per speaker.",
                "Use the filters to set price and score bounds. In full screen, select a point or open Results to see the corresponding speakers.",
            ),
            Page::Statistics => (
                "Read a Statistics chart",
                "The axes and legend describe the selected metrics and groups. A histogram counts measurements within each bin.",
                "Open Results and select a bin or group to see the speakers behind it. On a scatter or bar chart, select a mark to inspect a speaker.",
            ),
            Page::Ranking | Page::RankingMeasurements => (
                "Read the speaker rankings",
                "The preference score combines measured response characteristics and bass extension. The subwoofer and EQ variants model the corresponding setups.",
                "Use Filters to change the list. Open a model’s measurements to check which version produced each score.",
            ),
            Page::HeadphoneRanking => (
                "Read the headphone rankings",
                "The ranking uses the published score for the default measurement. The detail page names that measurement when you open another version.",
                "Open the headphone to see its target, source, and available measurements before comparing scores.",
            ),
            Page::EqLibrary | Page::EqPreset => (
                "Use an EQ preset",
                "A preset lists the preamp and filters for the selected speaker or headphone. The preamp leaves headroom for boosts.",
                "Choose the exact preset, then copy or export it to apply in your equalizer. Use the reference and EQ plots to check the change.",
            ),
            Page::SpeakerInfo => (
                "Check measurement provenance",
                "Data & EQ lists the measurement version, origin, quality and available review links. The source describes the setup and method.",
                "Check the origin and version before sharing a graph or comparing it with another measurement.",
            ),
            Page::GraphGallery => (
                "Find a plot in the gallery",
                "The gallery shows the graphs for the selected measurement.",
                "Select Saved images to find plots you can open and zoom offline.",
            ),
            _ => return None,
        };
        Some(HelpTopic {
            title,
            explanation,
            controls,
        })
    }

    /// Per-graph help title and explanation for every catalog entry.
    fn graph_help(graph: Option<&crate::types::GraphDef>) -> (&'static str, &'static str) {
        match graph {
            Some(graph) if matches!(graph.measurement, "CEA2034" | "CEA2034 Normalized") => (
                "Read a Spinorama",
                "On Axis shows the response straight ahead. Listening Window averages nearby angles. Sound Power summarizes radiation in all directions. The DI curves compare the Listening Window with Early Reflections or Sound Power.",
            ),
            Some(graph) if graph.renderer == GraphRenderer::Directivity => (
                "Read the off-axis curves",
                "Each curve shows the response at an angle in the named plane. On a normalized plot, each frequency is referenced to the on-axis response.",
            ),
            Some(graph)
                if matches!(
                    graph.renderer,
                    GraphRenderer::Contour | GraphRenderer::Surface3d
                ) =>
            {
                (
                    "Read the directivity map",
                    "The color scale shows level for each angle and frequency. Use the scale to compare directions at the same frequency.",
                )
            }
            Some(graph) if graph.renderer == GraphRenderer::Sphere => (
                "Read the directivity globe",
                "Distance from the center is frequency. Angle shows direction, with 0° straight ahead. Normalized graphs show level relative to the on-axis response.",
            ),
            Some(graph) if graph.measurement == "Group Delay" => (
                "Read group delay",
                "The speaker curve shows delay in milliseconds. The warning and alarm lines use bounds from a pink-impulse listening test. Dashed sections extend the endpoint values below 500 Hz and above 4 kHz.",
            ),
            Some(graph) if graph.measurement.starts_with("Frequency Response") => (
                "Read the headphone response",
                "This curve shows the headphone level at each frequency as measured on the fixture, against its reference target when one is shown. Peaks above the target sound emphasized; dips sound recessed.",
            ),
            Some(graph) if graph.measurement == "Target Deviation" => (
                "Read the target deviation",
                "Zero dB matches the reference target. Positive values are frequencies louder than the target and negative values are quieter, so a curve hugging zero follows the target closely.",
            ),
            Some(graph) if graph.measurement == "On Axis" => (
                "Read the on-axis response",
                "On Axis shows the measured level directly in front of the speaker at each frequency. Read level and phase against their own axes when both are shown.",
            ),
            Some(graph) if graph.renderer == GraphRenderer::PolarChart => (
                "Read the polar plot",
                "Each curve shows level versus angle at one frequency (a radar) or the score components of this speaker (the spider). Distance from the center is level; angle is direction, with 0° straight ahead.",
            ),
            Some(graph) if graph.renderer == GraphRenderer::BarChart => (
                "Read the EQ histogram",
                "Each bar counts how much correction the auto EQ applies in that band, before (histogram of the raw deviation) or after equalisation. Taller bars mean more of the band needed that much correction.",
            ),
            Some(graph) if graph.renderer == GraphRenderer::Subplot => (
                "Read the auto EQ summary",
                "Each mini chart shows one step of the automatic EQ: the measured response, the filters it computed, and the corrected result. Compare the before and after curves against the target line.",
            ),
            Some(graph) if graph.measurement.starts_with("filters_") => (
                "Read the EQ comparison",
                "Curves compare the response without EQ and with the automatic EQ applied, for the curve named in the graph title (spinorama, on-axis, listening window, or predicted in-room). Flatter is closer to the target.",
            ),
            Some(graph) if graph.measurement.starts_with("Estimated In-Room Response") => (
                "Read the predicted in-room response",
                "This curve estimates what the speaker sounds like in a typical room, combining the direct sound with early reflections. A gently falling slope with frequency is expected; normalized versions are referenced to the on-axis level.",
            ),
            Some(graph) if graph.measurement.contains("Reflections") => (
                "Read the reflections curves",
                "These curves group the sound that reaches the listener after bouncing off the named surfaces (floor, ceiling, walls), plus their total. Compare them with the direct sound to judge room influence.",
            ),
            Some(graph) if graph.measurement.contains("Directivity") => (
                "Read the directivity summary",
                "The curve summarizes how output falls off-axis with frequency. Higher and smoother means the speaker concentrates sound forward more evenly.",
            ),
            Some(graph) if graph.measurement == "eq_compare" => (
                "Compare reference and EQ",
                "The reference response and the equalised response are shown together so you can judge what the published EQ preset changes at each frequency.",
            ),
            _ => (
                "Read the selected plot",
                "Use the axis titles, units and legend to identify the measured quantities and curves. The measurement version and origin identify the source.",
            ),
        }
    }

    fn speaker_plot_help(&self) -> HelpTopic {
        let graph = self
            .speaker_graph_index()
            .and_then(|index| GRAPH_CATALOG.get(index));
        let (title, explanation) = Self::graph_help(graph);
        let controls = if self.pictures_only() {
            "Use Zoom image to enlarge the axes and legend on the published plot."
        } else if self.supports_frequency_inspection() {
            "Use Inspect to choose a frequency. Open Values to read each visible curve and its unit."
        } else if graph.is_some_and(|graph| graph.renderer == GraphRenderer::Sphere) {
            "Tap the measured globe or use the arrow keys to move the probe. The 3D estimate combines both measured planes at the selected frequency. Open Camera to rotate or zoom, and use Reset view to fit it again."
        } else if self.contour_view().is_some() {
            "Use Map or Polar cut to inspect the response. The arrow keys and step buttons move the probe. In 3D, open Camera to rotate or zoom, or use Reset view to fit the surface."
        } else {
            "Use the plot picker to switch graphs while keeping the same measurement version."
        };
        HelpTopic {
            title,
            explanation,
            controls,
        }
    }

    /// Opens a Spinorama URL using the published product and measurement IDs.
    pub fn open_website_link(&mut self, raw: &str, cx: &mut Context<Self>) {
        self.measurement_query = None;
        self.graph_search = None;
        self.discard_filter_drafts();
        self.open_link(raw, None, cx);
    }

    pub(super) fn open_link(
        &mut self,
        raw: &str,
        session: Option<LinkSession>,
        cx: &mut Context<Self>,
    ) {
        self.picture_viewer = None;
        self.expanded_eq_graph = None;
        if self.page != Page::OpenLink {
            self.links.back = self.page;
        }
        self.page = Page::OpenLink;
        self.links.input = raw.trim().to_owned();
        self.options_menu_open = None;
        self.display_open = false;
        let url = match links::website_url(raw) {
            Ok(url) => url,
            Err(message) => {
                self.link_failed(None, message, false);
                cx.notify();
                return;
            }
        };
        let link = match Link::parse(url.clone()) {
            Ok(link) => link,
            Err(message) => {
                self.link_failed(Some(url), message, false);
                cx.notify();
                return;
            }
        };
        match link.destination {
            Destination::Speaker(_) | Destination::Compare | Destination::Similar => {
                self.load_catalog(cx);
            }
            Destination::Headphone(_) => self.load_headphones(cx),
            _ => {}
        }
        self.links.status = Some(Status::Pending { link, session });
        self.advance_website_link(cx);
        cx.notify();
    }

    fn link_failed(&mut self, website: Option<Url>, message: impl Into<String>, retry: bool) {
        self.links.status = Some(Status::Failed {
            website,
            message: message.into(),
            retry,
        });
    }

    pub(super) fn advance_website_link(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::OpenLink || !matches!(self.links.status, Some(Status::Pending { .. }))
        {
            return;
        }
        let Some(Status::Pending { link, session }) = self.links.status.take() else {
            return;
        };
        let speaker_data = matches!(
            link.destination,
            Destination::Speaker(_) | Destination::Compare | Destination::Similar
        );
        let headphone_data = matches!(link.destination, Destination::Headphone(_));
        let waiting = if speaker_data && self.catalog.is_none() {
            Some(&self.catalog_load)
        } else if headphone_data && self.headphones.catalog.is_none() {
            Some(&self.headphones.load)
        } else {
            None
        };
        if let Some(state) = waiting {
            match state {
                LoadState::Error(error) => self.link_failed(
                    Some(link.url),
                    format!("Could not load the catalog. {error}"),
                    self.online_requests,
                ),
                LoadState::Idle if !self.online_requests => self.link_failed(
                    Some(link.url),
                    "Connect to load the catalog for this link.",
                    false,
                ),
                _ => self.links.status = Some(Status::Pending { link, session }),
            }
            return;
        }
        if let Err(message) = self.follow_website_link(&link, session.as_ref(), cx) {
            if self.catalog_refreshing
                && (speaker_data && self.catalog_freshness != CatalogFreshness::Current
                    || headphone_data && self.headphones.freshness != CatalogFreshness::Current)
            {
                self.links.status = Some(Status::Pending { link, session });
            } else {
                self.link_failed(Some(link.url), message, false);
            }
        }
    }

    fn follow_website_link(
        &mut self,
        link: &Link,
        session: Option<&LinkSession>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let query = links::params(&link.url);
        let back = self.links.back;
        let restored_measurement = match session {
            Some(LinkSession::Measurement(measurement)) => Some(measurement.as_ref()),
            _ => None,
        };
        match &link.destination {
            Destination::Browse => {
                self.browse.restore(&query);
                self.page = Page::Browse;
                self.load_catalog(cx);
            }
            Destination::Speaker(product) => {
                let (measurement, graph) = product.speaker(
                    self.catalog
                        .as_ref()
                        .ok_or("Speaker catalog unavailable.")?,
                )?;
                self.speaker_back = if let Some(view) = restored_measurement {
                    view.restore_back(self, Page::Browse, cx)
                } else {
                    self.measurement_link_return(back, Page::Speaker)
                };
                self.show_catalog_variant(measurement, graph, cx);
                if graph.is_none() {
                    self.prefer_published_speaker_graph(cx);
                }
                let _ = restored_measurement;
                if let Some(view) = restored_measurement {
                    view.restore_speaker(self, cx);
                }
            }
            Destination::Compare => {
                let comparison = match session {
                    Some(LinkSession::Compare(comparison)) => Some(comparison.as_ref()),
                    _ => None,
                };
                self.open_comparison_link(&link.url, back, comparison, cx)?;
            }
            Destination::Similar => {
                let name = links::value(&query, "speaker0");
                let graph =
                    crate::comparison::comparison_graph(links::value(&query, "measurement"))?;
                let neighbor = match session {
                    Some(LinkSession::Similar(similar)) => similar.neighbor.as_deref(),
                    _ => None,
                };
                self.open_similar_link(name, graph, back, neighbor, cx)?;
            }
            Destination::Ranking => {
                self.analysis.ranking.restore(&query);
                self.close_analysis_select();
                self.open_explore(Page::Ranking, cx);
            }
            Destination::Statistics => {
                self.analysis.restore(links::statistics(&query));
                self.open_explore(Page::Statistics, cx);
            }
            Destination::Eq(kind) => {
                self.page = back;
                self.open_eq_link(*kind, &query, cx);
            }
            Destination::Headphones | Destination::HeadphoneRanking => {
                let page = if matches!(link.destination, Destination::Headphones) {
                    Page::HeadphoneBrowse
                } else {
                    Page::HeadphoneRanking
                };
                self.open_headphones_link(page, &query, cx);
            }
            Destination::Headphone(product) => {
                let (graph, full) = product.headphone(
                    self.headphones
                        .catalog
                        .as_ref()
                        .ok_or("Headphone catalog unavailable.")?,
                )?;
                let back = if let Some(view) = restored_measurement {
                    view.restore_back(self, Page::Browse, cx)
                } else {
                    self.measurement_link_return(back, Page::HeadphoneDetail)
                };
                self.open_headphone_graph(graph, full, back, cx);
                if let Some(view) = restored_measurement {
                    self.page = Page::HeadphoneDetail;
                    self.headphone_section = view.section;
                    self.product_chart_expanded =
                        view.expanded && view.section == super::product_workspace::Section::Graphs;
                    self.headphones.display = view.display;
                    self.headphones.inspection.restore(view.inspection);
                }
            }
            Destination::Settings => self.page = Page::Settings,
            Destination::Help => {
                if back != Page::Help {
                    self.links.help_back = back;
                }
                self.links.help_topic = None;
                self.page = Page::Help;
            }
        }
        cx.notify();
        Ok(())
    }

    pub(super) fn render_link_status(&mut self, cx: &mut Context<Self>) -> Div {
        let page = match &self.links.status {
            Some(Status::Pending { link, .. }) => {
                let description = match &link.destination {
                    Destination::Speaker(product) | Destination::Headphone(product) => {
                        product.description()
                    }
                    Destination::Compare | Destination::Similar => {
                        let params = links::params(&link.url);
                        ["speaker0", "speaker1", "measurement"]
                            .into_iter()
                            .filter_map(|key| params.get(key).map(String::as_str))
                            .collect::<Vec<_>>()
                            .join(" · ")
                    }
                    _ => String::new(),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(!description.is_empty(), |el| {
                        el.child(div().font_weight(FontWeight::SEMIBOLD).child(description))
                    })
                    .child(
                        div()
                            .id("link-loading")
                            .role(Role::Status)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Spinner::new().size(SpinnerSize::Sm))
                            .child("Loading the linked measurement…"),
                    )
            }
            Some(Status::Failed {
                website,
                message,
                retry,
            }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .id("link-recovery")
                        .debug_selector(|| "link-recovery".into())
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child("Couldn’t open this link"),
                )
                .child(message.clone())
                .when_some(website.as_ref(), |el, website| {
                    let retry_url = website.clone();
                    let website = website.clone();
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("open-link-website-area")
                                    .debug_selector(|| "open-link-website".into())
                                    .child(
                                        Button::new("open-link-website", "Open website").on_click(
                                            move |_, cx| links::open_website(website.as_str(), cx),
                                        ),
                                    ),
                            )
                            .when(*retry, |el| {
                                el.child(Button::new("retry-website-link", "Retry").on_click_event(
                                    cx.listener(move |app, _, _, cx| {
                                        app.open_website_link(retry_url.as_str(), cx);
                                    }),
                                ))
                            }),
                    )
                }),
            None => div(),
        };
        let body = page.when(
            matches!(self.links.status, Some(Status::Failed { .. })),
            |el| {
                el.child(self.render_link_entry(cx))
                    .when(!self.online_requests, |el| {
                        el.child(
                            Button::new("link-show-saved", "Browse saved views").on_click_event(
                                cx.listener(|app, _, _, cx| {
                                    app.links.status = None;
                                    app.open_saved_category(
                                        super::navigation::SavedCategory::Views,
                                    );
                                    cx.notify();
                                }),
                            ),
                        )
                    })
            },
        );
        self.render_help_body(body, cx)
    }

    pub(super) fn render_help(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let heading = |text: &'static str| {
            div()
                .id(text)
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(text)
                .font_weight(FontWeight::BOLD)
                .child(text)
        };
        let paragraph = |text: &'static str| {
            div()
                .id(text)
                .role(Role::Paragraph)
                .aria_label(text)
                .text_color(theme.text_secondary)
                .child(text)
        };
        let style = |title, text| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading(title))
                .child(paragraph(text))
        };
        let manual = [
            ("Understand Spinorama measurements", "01_intro"),
            ("Install and run Spinorama", "02_install"),
            ("Add speaker metadata", "03_metadata"),
            ("Digitize a graph image", "03_digitalisation"),
            ("Use the Python library", "04_library"),
            ("FAQ", "05_faq"),
            ("Measurement sources", "06_sources"),
            ("Bibliography", "07_biblio"),
            ("Compute a Spinorama", "08_compute_spin"),
            ("Spinorama REST API", "09_api"),
        ];
        let body = div()
            .flex().flex_col().gap_3()
            .when_some(self.links.help_topic, |el, topic| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.surface)
                        .p_3()
                        .child(
                            div()
                                .id("help-topic-title")
                                .debug_selector(|| "help-topic-title".into())
                                .role(Role::Heading)
                                .aria_level(2)
                                .aria_label(topic.title)
                                .font_weight(FontWeight::BOLD)
                                .child(topic.title),
                        )
                        .children([topic.explanation, topic.controls].map(paragraph)),
                )
            })
            .child(heading("Open a Spinorama link"))
            .child(self.render_link_entry(cx))
            .when(self.links.help_topic.is_none(), |el| el
                .child(style("Read the graphs", "On Axis shows the response straight ahead. Listening Window averages nearby angles. Directivity Index describes how strongly the speaker directs sound. Use Inspect on an interactive plot to read values at a frequency."))
                .child(style("Understand the scores", "Preference scores summarize measured frequency response and bass extension. Scores with a subwoofer and scores after EQ model those specific setups."))
                .child(style("Use an EQ preset", "Open a preset to see its filters and preamp. Apply the listed preamp with the filters to leave headroom. Compare reference and EQ graphs when both are available."))
                .child(style("Check who measured it", "Data & EQ lists the measurement origin, version, quality and review links. Measurements from different sources can use different methods."))
            )
            .child(style("Access interactive data", "The app opens interactive measurements when the source allows distribution. Published pictures are available offline after viewing."))
            .child(style("Measurement data license", "Spinorama publishes measurements under CC BY-NC-SA 4.0 unless the measurements specify other terms. Credit the original creator and source, link to the license and indicate any changes."))
            .child(Button::new("help-measurement-license", "Measurement licensing FAQ").on_click(|_, cx| {
                links::open_website("https://www.spinorama.org/docs/05_faq.html#measurement-data-license", cx)
            }))
            .when(!cfg!(target_family = "wasm"), |el| el.child(style("Use Spinorama offline", "Open Browse while connected to save the catalogs and EQ libraries. The app also keeps recent published plot images you view and EQ files you copy.")))
            .child(heading("Online manual"))
            .children(manual.into_iter().enumerate().map(|(index, (label, slug))| {
                let url = format!("{}docs/{slug}.html", crate::catalog::SITE);
                Button::new(("help-manual", index), label)
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, cx| crate::links::open_website(&url, cx))
            }))
            .child(div().flex().flex_wrap().gap_2()
                .child(div().flex().items_center().gap_1()
                    .child(super::icons::WebsiteIcon::Github.element(px(16.0)).text_color(theme.text_secondary))
                    .child(Button::new("help-source", "Source code")
                        .on_click(|_, cx| links::open_website("https://github.com/spinorama-org/spinorama", cx))))
                .child(div().flex().items_center().gap_1()
                    .child(super::icons::WebsiteIcon::Bug.element(px(16.0)).text_color(theme.text_secondary))
                    .child(Button::new("help-bugs", "Report a bug")
                        .on_click(|_, cx| links::open_website("https://github.com/spinorama-org/spinorama/issues", cx)))));
        self.render_help_body(body, cx)
    }

    fn render_link_entry(&self, cx: &mut Context<Self>) -> Div {
        let app = cx.entity().downgrade();
        let submit = app.clone();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w(gpui::px(self.content_width.min(320.0)))
                    .max_w(gpui::px(540.0))
                    .child(with_software_keyboard(
                        Input::new("website-link")
                            .aria_label("Spinorama website link")
                            .placeholder("https://www.spinorama.org/…")
                            .value(self.links.input.clone())
                            .on_text_change(move |text, _, cx| {
                                let _ = app.update(cx, |app, cx| {
                                    app.links.input = text.to_owned();
                                    cx.notify();
                                });
                            })
                            .on_submit(move |text, _, cx| {
                                let _ =
                                    submit.update(cx, |app, cx| app.open_website_link(text, cx));
                            }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("open-website-link", "Open link")
                            .disabled(self.links.input.trim().is_empty())
                            .on_click_event(cx.listener(|app, _, _, cx| {
                                let input = app.links.input.clone();
                                app.open_website_link(&input, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("paste-website-link-area")
                            .debug_selector(|| "paste-website-link".into())
                            .child(
                                Button::new("paste-website-link", "Paste and open")
                                    .variant(ButtonVariant::Secondary)
                                    .on_click_event(cx.listener(|app, _, _, cx| {
                                        let input = cx
                                            .read_from_clipboard()
                                            .and_then(|item| item.text())
                                            .unwrap_or_default();
                                        app.open_website_link(&input, cx);
                                    })),
                            ),
                    ),
            )
    }

    fn render_help_body(&mut self, body: Div, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("help-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(cx.design().spacing.card_padding))
                    .child(body),
            )
    }

    pub(super) fn speaker_link_button(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let catalog = self.catalog.as_ref()?;
        let measurement = self.current_catalog_measurement(catalog)?;
        let graph = if self.page == Page::Speaker {
            Some(self.speaker_graph_index()?)
        } else {
            None
        };
        if let Some(images) = catalog.plot_images(&measurement)
            && graph.map_or_else(
                || images.is_empty(),
                |_| !images.iter().any(|name| name == self.picture_measurement()),
            )
        {
            return None;
        }
        Some(self.website_link_button(
            "copy-speaker-link",
            links::speaker_url(&measurement, graph),
            |action| {
                if compact {
                    Button::new("copy-speaker-link", action.compact_label()).size(ButtonSize::Sm)
                } else {
                    Button::new("copy-speaker-link", action.label())
                }
            },
            cx,
        ))
    }

    pub(super) fn website_link_button(
        &self,
        id: &'static str,
        url: String,
        button: impl FnOnce(LinkAction) -> Button,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let action = LinkAction::for_link(cx, self.links.copied.as_ref() == Some(&url));
        Self::plot_control_action(
            id,
            button(action),
            action.label(),
            cx,
            move |app, window, cx| {
                if app.root_menu_open {
                    app.close_root_menu(window, cx);
                }
                app.links.copied = links::share_or_copy_website_link(&url, cx).then(|| url.clone());
            },
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_catalog_graph_has_specific_help() {
        for graph in crate::types::GRAPH_CATALOG {
            let (title, explanation) = SpinoramaApp::graph_help(Some(graph));
            assert_ne!(
                title, "Read the selected plot",
                "{} has no specific help",
                graph.label
            );
            assert!(!explanation.is_empty(), "{}", graph.label);
        }
    }

    use super::*;
    use crate::preferences::LocalState;
    use gpui::{
        ClipboardItem, Edges, Modifiers, MouseButton, TestAppContext, VisualTestContext, size,
    };

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let point = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn a_phone_pastes_a_graph_link_from_cached_data_and_recovers_from_a_stale_link(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(directory.path()));
        std::fs::write(
            local
                .catalog_cache_path(crate::published_catalog::CatalogFile::Speakers)
                .unwrap(),
            crate::analytics::FIXTURE,
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.open_website_link(
                "https://www.spinorama.org/scores.html?search=A+Pair&quality=high",
                cx,
            );
            app.open_help(cx);
            app.with_safe_area(|| Edges {
                top: px(44.0),
                bottom: px(26.0),
                left: px(0.0),
                right: px(0.0),
            })
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("navigation-back").unwrap().origin.y >= px(44.0));

        let canonical = "https://www.spinorama.org/speakers/A%20Pair/Vendor/alt_eq/On%20Axis.html";
        cx.write_to_clipboard(ClipboardItem::new_string(
            canonical.replacen("https:", "http:", 1),
        ));
        click(&mut cx, "paste-website-link");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.catalog_freshness, CatalogFreshness::Saved);
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
                assert_eq!(app.selected_version.as_deref(), Some("alt_eq"));
                assert_eq!(app.picture_measurement(), "On Axis");
            })
            .unwrap();

        click(&mut cx, "open-root-menu");
        click(&mut cx, "copy-speaker-link");
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(canonical)
        );
        click(&mut cx, "open-root-menu");
        click(&mut cx, "context-help");
        assert!(cx.debug_bounds("help-topic-title").is_some());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Read the on-axis response"));
            assert!(tree.contains("Use Zoom image"));
        }
        window
            .update(&mut cx, |app, _, cx| {
                app.open_website_link("https://www.spinorama.org/docs/index.html", cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("help-topic-title").is_none());
        click(&mut cx, "navigation-back");
        click(&mut cx, "open-root-menu");
        click(&mut cx, "copy-speaker-link");
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(canonical)
        );
        window
            .update(&mut cx, |app, _, cx| {
                app.open_website_link(
                    "spinorama://open/speakers/A%20Pair/Removed/index_alt.html",
                    cx,
                );
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("link-recovery").is_some());
        assert!(cx.debug_bounds("open-link-website").is_some());
        click(&mut cx, "navigation-back");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.selected_version.as_deref(), Some("alt_eq"));
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        window.update(&mut cx, |app, _, cx| {
            assert_eq!(app.page, Page::Ranking);
            assert_eq!(app.analysis.ranking.query, "A Pair");
            assert_eq!(app.analysis.ranking.search.active_filters(), 1);
            app.open_website_link(
                "https://www.spinorama.org/statistics.html?brand=A&quality=high%2Cmedium&priceMax=125&scoreMin=4",
                cx,
            );
            assert_eq!(app.page, Page::Statistics);
            let stats = app.analysis.snapshot().unwrap();
            assert_eq!(stats.filter.brand, "A");
            assert_eq!(stats.filter.quality, "high,medium");
            assert_eq!(stats.query.price_range, (None, Some(125.0)));
            assert_eq!(stats.query.score_range, (Some(4.0), None));
        }).unwrap();
    }
}
