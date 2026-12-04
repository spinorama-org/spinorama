use super::SpinoramaApp;
use crate::public_assets::{PlotImage, PublicAssets};
use gpui::prelude::*;
use gpui::{Context, Div, Image, Img, ObjectFit, Role, WeakEntity, div, img, px};
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, Spinner, SpinnerSize};
use std::future::Future;
use std::sync::Arc;

pub(super) fn plot_picture(image: Arc<Image>, width: f32) -> Img {
    // An absolute width lets GPUI derive the scaled height from the decoded image.
    img(image)
        .w(px(width))
        .max_w_full()
        .object_fit(ObjectFit::Contain)
        .with_fallback(|| {
            div()
                .child("This plot image could not be displayed.")
                .into_any_element()
        })
}

#[derive(Default)]
pub(super) struct PublishedPicture {
    url: String,
    rendition: Option<String>,
    published: bool,
    revision: u64,
    result: Option<Result<PlotImage, String>>,
}

#[cfg(all(target_os = "macos", feature = "capture-bench"))]
impl PublishedPicture {
    pub(super) fn capture(url: String, result: Result<PlotImage, String>) -> Self {
        Self {
            url,
            published: true,
            result: Some(result),
            ..Self::default()
        }
    }
}

impl SpinoramaApp {
    pub(super) fn public_assets(&self) -> PublicAssets {
        PublicAssets::new(
            self.local_state.public_asset_directory(),
            self.online_requests,
        )
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn data_task<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
        cx: &gpui::App,
    ) -> gpui::Task<Result<T, String>> {
        let runtime = self.runtime.clone();
        let online = self.online_requests;
        cx.background_executor().spawn(async move {
            if online {
                runtime.spawn(work).await?
            } else {
                work.await
            }
        })
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn data_task<T, F>(&self, work: F, _: &gpui::App) -> F
    where
        F: Future<Output = Result<T, String>>,
    {
        work
    }

    pub(super) fn ensure_public_picture(
        &mut self,
        url: &str,
        published: bool,
        cx: &mut Context<Self>,
    ) {
        self.ensure_picture_rendition(url, published, None, cx);
    }

    pub(super) fn ensure_picture_rendition(
        &mut self,
        url: &str,
        published: bool,
        rendition: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.published_picture.url != url
            || self.published_picture.published != published
            || self.published_picture.rendition != rendition
        {
            self.load_public_picture(url.to_owned(), published, rendition, cx);
        }
    }

    fn load_public_picture(
        &mut self,
        url: String,
        published: bool,
        rendition: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.published_picture.revision = self.published_picture.revision.wrapping_add(1);
        self.published_picture.url = url.clone();
        self.published_picture.published = published;
        self.published_picture.rendition = rendition.clone();
        self.published_picture.result = None;
        let revision = self.published_picture.revision;
        let mut assets = self.public_assets();
        assets.online &= published;
        let task = self.data_task(
            async move {
                if let Some(rendition) = rendition
                    && let Ok(picture) = assets.picture(rendition).await
                {
                    return Ok(picture);
                }
                assets.picture(url).await
            },
            cx,
        );
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let result = task.await;
            let _ = app.update(cx, |app, cx| {
                if app.published_picture.revision == revision {
                    app.published_picture.result = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_public_picture(
        &self,
        url: &str,
        zoom_title: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let result = (self.published_picture.url == url)
            .then_some(self.published_picture.result.as_ref())
            .flatten();
        match result {
            Some(Ok(image)) => div()
                .when_some(zoom_title, |el, title| {
                    el.child(Self::picture_zoom_button(
                        "speaker-picture-zoom",
                        title,
                        image,
                        cx,
                    ))
                })
                .when(image.saved, |el| {
                    let source = "Saved plot image";
                    el.child(
                        div()
                            .id("speaker-picture-source")
                            .role(Role::Status)
                            .aria_label(source)
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(source),
                    )
                })
                .child(
                    plot_picture(image.value.clone(), self.content_width)
                        .max_h(px((self.content_height
                            - super::navigation::TOOLBAR_HEIGHT * 2.)
                            .max(1.))),
                ),
            Some(Err(error)) => {
                let url = url.to_owned();
                let published = self.published_picture.published;
                let rendition = self.published_picture.rendition.clone();
                let message = if published {
                    format!("Plot image unavailable. {error}")
                } else {
                    "No public plot image for this graph.".into()
                };
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .text_color(theme.text_secondary)
                    .child(div().min_w_0().max_w_full().child(message))
                    .when(self.online_requests && published, |el| {
                        el.child(Button::new("public-picture-retry", "Retry").on_click_event(
                            cx.listener(move |app, _, _, cx| {
                                app.load_public_picture(
                                    url.clone(),
                                    published,
                                    rendition.clone(),
                                    cx,
                                )
                            }),
                        ))
                    })
            }
            None => div()
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new().size(SpinnerSize::Sm))
                .child("Loading plot image…"),
        }
    }
}
