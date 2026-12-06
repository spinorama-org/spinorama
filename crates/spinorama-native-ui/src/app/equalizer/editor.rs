use super::*;
use crate::app::drag_surface::{Phase, interactive};
use crate::app::response_preview::trace;
use crate::eq::Filter;
use crate::types::GenericTrace;
use gpui::{Pixels, Point, relative};

struct Band {
    kind: u8,
    frequency: String,
    gain: String,
    q: String,
}

impl From<Filter> for Band {
    fn from(f: Filter) -> Self {
        Self {
            kind: f.kind,
            frequency: f.freq.to_string(),
            gain: f.gain.to_string(),
            q: f.q.to_string(),
        }
    }
}

fn flat_band() -> Band {
    Filter {
        kind: 3,
        freq: 1000.,
        gain: 0.,
        q: 1.,
    }
    .into()
}

fn number(raw: &str, min: f64, max: f64, label: &str) -> Result<f64, String> {
    raw.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|x| (min..=max).contains(x))
        .ok_or_else(|| format!("{label} must be between {min} and {max}."))
}

pub(super) struct Draft {
    name: String,
    preamp: String,
    bands: Vec<Band>,
    band: usize,
    curve: Option<usize>,
    drag: Option<BandDrag>,
    bypass: Option<Bypass>,
    bypass_blur: Option<gpui::Subscription>,
    reference: Result<Vec<GenericTrace>, String>,
    reference_label: String,
    _loading: Option<Task<()>>,
    return_page: Page,
}

#[derive(Clone, Copy, PartialEq)]
enum Bypass {
    Pointer(Option<u64>),
    Keyboard,
    Accessible,
}

#[derive(Clone, Copy)]
struct BandDrag {
    contact: Option<u64>,
    range: (f64, f64),
    offset: Point<Pixels>,
}

impl Draft {
    fn preset(&self) -> Result<Preset, String> {
        if self.name.trim().is_empty() {
            return Err("Enter a preset name.".into());
        }
        let peq = self
            .bands
            .iter()
            .map(|b| {
                Ok(Filter {
                    kind: b.kind,
                    freq: number(&b.frequency, 10., 22000., "Frequency (Hz)")?,
                    gain: if matches!(b.kind, 3 | 5 | 6) {
                        number(&b.gain, -30., 30., "Gain (dB)")?
                    } else {
                        0.
                    },
                    q: number(&b.q, 0.05, 50., "Q")?,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Preset {
            display_name: self.name.trim().into(),
            filename: String::new(),
            preamp_gain: number(&self.preamp, -60., 24., "Preamp (dB)")?,
            peq,
        })
    }

    fn baseline(&self, frequency: f64) -> f64 {
        self.reference
            .as_ref()
            .ok()
            .and_then(|curves| self.curve.and_then(|i| curves.get(i)))
            .and_then(|r| crate::data_export::sample_log(&r.x, &r.y, frequency))
            .unwrap_or(0.)
    }

    fn preview(&self, preset: &Preset) -> (Vec<GenericTrace>, &'static str) {
        let mut grid = crate::data_export::log_grid(361);
        grid.extend(preset.peq.iter().map(|b| b.freq));
        let reference = self
            .reference
            .as_ref()
            .ok()
            .and_then(|t| self.curve.and_then(|index| t.get(index)));
        if let Some(r) = reference {
            grid.extend_from_slice(&r.x);
        }
        grid.sort_by(f64::total_cmp);
        grid.dedup();
        if let Some(reference) = reference {
            grid.retain(|f| {
                reference.x.first().is_some_and(|lo| f >= lo)
                    && reference.x.last().is_some_and(|hi| f <= hi)
            });
            let gain = preset.response_db(&grid, 48000.);
            let corrected = grid
                .iter()
                .zip(gain)
                .map(|(f, gain)| {
                    crate::data_export::sample_log(&reference.x, &reference.y, *f)
                        .unwrap_or(f64::NAN)
                        + gain
                })
                .collect();
            (
                vec![
                    trace(
                        "Measured",
                        reference.x.clone(),
                        reference.y.clone(),
                        (60, 130, 195),
                    ),
                    trace("With EQ", grid, corrected, (221, 125, 40)),
                ],
                "Relative SPL (dB)",
            )
        } else {
            let y = preset.response_db(&grid, 48000.);
            (vec![trace("EQ gain", grid, y, (60, 130, 195))], "Gain (dB)")
        }
    }
}

impl SpinoramaApp {
    pub(in crate::app) fn create_eq_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let name = self.selected_speaker.clone()?;
        Some(Self::plot_control_action(
            "create-speaker-eq",
            Button::new("create-speaker-eq-button", "Manual EQ").variant(ButtonVariant::Secondary),
            "Create speaker EQ",
            cx,
            move |app, window, cx| {
                if app.root_menu_open {
                    app.close_root_menu(window, cx);
                }
                app.start_eq_editor(name.clone(), None, cx);
            },
        ))
    }

    pub(super) fn start_eq_editor(
        &mut self,
        product: String,
        original: Option<Preset>,
        cx: &mut Context<Self>,
    ) {
        let from = self.page;
        let mut reference = self
            .selected_published_plot()
            .filter(|m| m.speaker == product)
            .or_else(|| self.browse_catalog()?.default_measurement(&product));
        if let Some(m) = &mut reference
            && let Some(base) = m.version.strip_suffix("_eq")
        {
            m.version = base.into();
        }
        if self.page != Page::EqPreset {
            self.open_eq(EqKind::Speaker, Some(product.clone()), cx);
        }
        let (name, preamp, bands) = match original {
            Some(p) => (
                format!("{} (custom)", p.display_name),
                p.preamp_gain.to_string(),
                p.peq.into_iter().map(Band::from).collect(),
            ),
            None => (format!("{product} EQ"), "0".into(), vec![flat_band()]),
        };
        let reference_label = reference.as_ref().map(|m| m.label()).unwrap_or_default();
        let loading = reference.map(|m| {
            let task = self.load_reference_curves(m, cx);
            cx.spawn(async move |app, cx| {
                let curves = task.await;
                let _ = app.update(cx, |app, cx| {
                    if let Some(draft) = &mut app.eq.draft {
                        draft.reference = curves;
                        cx.notify();
                    }
                });
            })
        });
        self.eq.draft = Some(Draft {
            name,
            preamp,
            bands,
            band: 0,
            curve: Some(0),
            drag: None,
            bypass: None,
            bypass_blur: None,
            reference: Err(if loading.is_some() {
                "Loading measured response…"
            } else {
                "No reference measurement."
            }
            .into()),
            reference_label,
            _loading: loading,
            return_page: from,
        });
        cx.notify();
    }

    fn draft_input(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        value: &str,
        cx: &Context<Self>,
        set: impl Fn(&mut Draft, String) + 'static,
    ) -> Div {
        let app = cx.entity().downgrade();
        div()
            .debug_selector(move || format!("eq-field-{label}"))
            .w(px(if label == "Preset name" { 224. } else { 112. }))
            .child(with_software_keyboard(
                Input::new(id)
                    .label(label)
                    .aria_label(label)
                    .value(value.to_owned())
                    .on_text_change(move |text, _, cx| {
                        let _ = app.update(cx, |app, cx| {
                            if let Some(draft) = &mut app.eq.draft {
                                set(draft, text.into());
                                cx.notify();
                            }
                        });
                    }),
            ))
    }

    fn band_overlay(
        &self,
        draft: &Draft,
        preset: &Preset,
        range: (f64, f64),
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let layer = div()
            .id("eq-band-handles")
            .debug_selector(|| "eq-band-handles".into())
            .absolute()
            .inset_0()
            .overflow_hidden();
        let span = (22_000_f64 / 10.).ln();
        let markers: Vec<_> = preset
            .peq
            .iter()
            .map(|b| {
                let x = (b.freq / 10.).ln() / span;
                let y = (range.1 - (draft.baseline(b.freq) + preset.preamp_gain + b.gain))
                    / (range.1 - range.0);
                (x as f32, y as f32)
            })
            .collect();
        let layer = layer.children(markers.iter().enumerate().map(|(i, (x, y))| {
            div()
                .debug_selector(move || format!("eq-handle-{i}"))
                .absolute()
                .left(relative(*x))
                .top(relative(*y))
                .ml(px(-11.))
                .mt(px(-11.))
                .size(px(22.))
                .rounded_full()
                .bg(if i == draft.band {
                    cx.theme().accent
                } else {
                    cx.theme().surface
                })
                .border_1()
                .border_color(cx.theme().text_primary)
                .text_color(if i == draft.band {
                    cx.theme().text_on_accent
                } else {
                    cx.theme().text_primary
                })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .child((i + 1).to_string())
        }));
        let preamp = preset.preamp_gain;
        interactive(layer, cx, move |app, phase, contact, area, pointer| {
            let Some(d) = app.eq.draft.as_mut() else {
                return false;
            };
            match phase {
                Phase::Start if d.drag.is_none() && area.contains(&pointer) => {
                    let hit = markers
                        .iter()
                        .enumerate()
                        .map(|(i, (x, y))| {
                            let offset = gpui::point(
                                area.left() + area.size.width * *x,
                                area.top() + area.size.height * *y,
                            ) - pointer;
                            (i, offset, f32::from(offset.x).hypot(f32::from(offset.y)))
                        })
                        .filter(|(_, _, distance)| *distance <= 24.)
                        .min_by(|a, b| {
                            a.2.total_cmp(&b.2)
                                .then_with(|| (b.0 == d.band).cmp(&(a.0 == d.band)))
                        });
                    let Some((i, offset, _)) = hit else {
                        return false;
                    };
                    d.band = i;
                    d.drag = Some(BandDrag {
                        contact,
                        range,
                        offset,
                    });
                }
                Phase::Move | Phase::End => {
                    let Some(drag) = d.drag.filter(|drag| drag.contact == contact) else {
                        return false;
                    };
                    if matches!(phase, Phase::End) {
                        d.drag = None;
                    } else {
                        let point = pointer + drag.offset;
                        let x = f64::from((point.x - area.left()) / area.size.width).clamp(0., 1.);
                        let frequency = (10. * (span * x).exp()).round().clamp(10., 22_000.);
                        let y = f64::from((point.y - area.top()) / area.size.height);
                        let gain =
                            (range.1 - y * (range.1 - range.0) - preamp - d.baseline(frequency))
                                .clamp(-30., 30.);
                        if let Some(band) = d.bands.get_mut(d.band) {
                            band.frequency = format!("{frequency:.0}");
                            if matches!(band.kind, 3 | 5 | 6) {
                                band.gain = format!("{gain:.1}");
                            }
                        }
                    }
                }
                _ => return false,
            }
            true
        })
        .into_any_element()
    }

    fn bypass_control(&self, bypass: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = Button::focus_handle_for("eq-hold-bypass", cx);
        let key_focus = focus.clone();
        let accessible = cx.entity().downgrade();
        let button = div()
            .id("eq-hold-bypass")
            .debug_selector(|| "eq-hold-bypass".into())
            .track_focus(&focus)
            .tab_stop(true)
            .role(Role::Button)
            .aria_description("Hold Space for the uncorrected response. Release to restore EQ.")
            .on_key_down(
                cx.listener(move |app, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "space"
                        && let Some(draft) = &mut app.eq.draft
                    {
                        if !event.is_held {
                            draft.bypass = Some(Bypass::Keyboard);
                            draft.bypass_blur =
                                Some(cx.on_blur(&key_focus, window, |app, _, cx| {
                                    if let Some(draft) = &mut app.eq.draft {
                                        draft.bypass = None;
                                        draft.bypass_blur = None;
                                        cx.notify();
                                    }
                                }));
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .on_key_up(cx.listener(|app, event: &gpui::KeyUpEvent, _, cx| {
                if event.keystroke.key == "space"
                    && let Some(draft) = &mut app.eq.draft
                {
                    draft.bypass = None;
                    draft.bypass_blur = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                let _ = accessible.update(cx, |app, cx| {
                    if let Some(draft) = &mut app.eq.draft {
                        draft.bypass = draft.bypass.is_none().then_some(Bypass::Accessible);
                        cx.notify();
                    }
                });
            })
            .aria_label("Hold to bypass EQ preview")
            .relative()
            .px_2()
            .py_1()
            .border_1()
            .rounded_md()
            .border_color(cx.theme().border)
            .bg(if bypass {
                cx.theme().accent_muted
            } else {
                cx.theme().surface
            })
            .cursor_pointer()
            .child(
                div()
                    .when(bypass, |el| el.debug_selector(|| "eq-bypassed".into()))
                    .child(if bypass { "Bypassed" } else { "Hold to bypass" }),
            );
        interactive(button, cx, |app, phase, contact, area, position| {
            let Some(d) = &mut app.eq.draft else {
                return false;
            };
            match phase {
                Phase::Start if area.contains(&position) && d.bypass.is_none() => {
                    d.bypass = Some(Bypass::Pointer(contact))
                }
                Phase::End if d.bypass == Some(Bypass::Pointer(contact)) => d.bypass = None,
                _ => return false,
            }
            true
        })
    }

    pub(super) fn render_eq_editor(&self, draft: &Draft, cx: &mut Context<Self>) -> Div {
        let preset = draft.preset();
        let i = draft.band;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_lg().child("Speaker EQ"))
                    .child(
                        div().debug_selector(|| "eq-save-draft".into()).child(
                            Button::new("eq-save-draft", "Save preset")
                                .disabled(preset.is_err())
                                .on_click_event(cx.listener(|app, _, _, cx| {
                                    if let Some(d) = &app.eq.draft
                                        && let Ok(p) = d.preset()
                                        && let Some(name) = app.eq.product.clone()
                                    {
                                        let library = app
                                            .eq
                                            .library(EqKind::Speaker)
                                            .and_then(|l| l.get(&name));
                                        let key = (1..)
                                            .map(|i| format!("custom-{i}"))
                                            .find(|key| {
                                                !app.eq
                                                    .generated
                                                    .iter()
                                                    .any(|e| e.product == name && e.key == *key)
                                                    && library.is_none_or(|l| {
                                                        l.preset(Some(key)).is_none()
                                                    })
                                            })
                                            .unwrap();
                                        match app.store_generated_preset(
                                            EqKind::Speaker,
                                            &name,
                                            &key,
                                            p,
                                        ) {
                                            Ok(()) => {
                                                app.eq.reset_preset(Some(key));
                                                app.eq.generation_status = None;
                                            }
                                            Err(error) => app.eq.generation_status = Some(error),
                                        }
                                        cx.notify();
                                    }
                                })),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(self.draft_input(
                        "edit-eq-name",
                        "Preset name",
                        &draft.name,
                        cx,
                        |d, v| d.name = v,
                    ))
                    .child(self.draft_input(
                        "edit-eq-preamp",
                        "Preamp (dB)",
                        &draft.preamp,
                        cx,
                        |d, v| d.preamp = v,
                    )),
            );
        if let Ok(curves) = &draft.reference {
            body = body
                .child(
                    self.choose(
                        "edit-eq-curve",
                        None,
                        draft.curve,
                        std::iter::once((None, "EQ gain".into()))
                            .chain(
                                curves
                                    .iter()
                                    .enumerate()
                                    .map(|(i, t)| (Some(i), t.name.clone())),
                            )
                            .collect(),
                        cx,
                        |app, i, _| {
                            if let Some(d) = &mut app.eq.draft {
                                d.curve = i
                            }
                        },
                    )
                    .width(210.),
                )
                .child(div().text_sm().child(draft.reference_label.clone()));
        } else if let Err(info) = &draft.reference {
            body = body.child(div().text_sm().child(info.clone()));
        }
        if let Ok(p) = &preset {
            let (mut traces, title) = draft.preview(p);
            let range = draft.drag.map(|drag| drag.range).unwrap_or_else(|| {
                let levels = traces
                    .iter()
                    .flat_map(|t| t.y.iter().copied())
                    .chain(
                        p.peq
                            .iter()
                            .map(|b| draft.baseline(b.freq) + p.preamp_gain + b.gain),
                    )
                    .filter(|v| v.is_finite());
                let (low, high) =
                    levels.fold((-6_f64, 6_f64), |(lo, hi), y| (lo.min(y), hi.max(y)));
                (
                    ((low - 3.) / 6.).floor() * 6.,
                    ((high + 3.) / 6.).ceil() * 6.,
                )
            });
            let bypass = draft.bypass.is_some();
            if bypass {
                if traces.len() > 1 {
                    traces.truncate(1);
                } else {
                    traces[0].y.fill(0.);
                }
            }
            let button = self.bypass_control(bypass, cx);
            let overlay = self.band_overlay(draft, p, range, cx);
            body = body
                .child(div().flex().child(button))
                .child(self.response_preview(
                    traces,
                    title,
                    self.content_width,
                    Some((range, overlay)),
                    cx,
                ));
            let grid = crate::data_export::log_grid(361)
                .into_iter()
                .chain(p.peq.iter().map(|b| b.freq))
                .collect::<Vec<_>>();
            let peak = p
                .response_db(&grid, 48_000.)
                .into_iter()
                .fold(f64::NEG_INFINITY, f64::max);
            if peak > 0.05 {
                let adjusted = ((p.preamp_gain - peak) * 10.).floor() / 10.;
                body = body.child(
                    div().flex().child(
                        Button::new(
                            "eq-reserve-headroom",
                            format!("Allow {:.1} dB headroom", peak),
                        )
                        .variant(ButtonVariant::Secondary)
                        .on_click_event(cx.listener(
                            move |app, _, _, cx| {
                                if let Some(d) = &mut app.eq.draft {
                                    d.preamp = adjusted.max(-60.).to_string();
                                    cx.notify();
                                }
                            },
                        )),
                    ),
                );
            }
        }
        let mut controls = div().flex().flex_wrap().gap_2().items_center();
        if let Some(band) = draft.bands.get(i) {
            controls = controls
                .child(
                    self.choose(
                        "edit-eq-band",
                        None,
                        i,
                        draft
                            .bands
                            .iter()
                            .enumerate()
                            .map(|(j, b)| (j, format!("Band {} · {} Hz", j + 1, b.frequency)))
                            .collect(),
                        cx,
                        |app, j, _| {
                            if let Some(d) = &mut app.eq.draft {
                                d.band = j
                            }
                        },
                    )
                    .width(170.),
                )
                .child(
                    self.choose(
                        "edit-eq-type",
                        None,
                        band.kind,
                        [
                            (3, "Peaking"),
                            (5, "Low shelf"),
                            (6, "High shelf"),
                            (0, "Low-pass"),
                            (1, "High-pass"),
                            (2, "Band-pass"),
                            (4, "Notch"),
                        ]
                        .map(|(k, v)| (k, v.to_string()))
                        .into(),
                        cx,
                        move |app, k, _| {
                            if let Some(b) = app.eq.draft.as_mut().and_then(|d| d.bands.get_mut(i))
                            {
                                b.kind = k
                            }
                        },
                    )
                    .width(128.),
                )
                .child(self.draft_input(
                    ("edit-eq-freq", i),
                    "Frequency (Hz)",
                    &band.frequency,
                    cx,
                    move |d, v| {
                        if let Some(band) = d.bands.get_mut(i) {
                            band.frequency = v;
                        }
                    },
                ))
                .when(matches!(band.kind, 3 | 5 | 6), |c| {
                    c.child(self.draft_input(
                        ("edit-eq-gain", i),
                        "Gain (dB)",
                        &band.gain,
                        cx,
                        move |d, v| {
                            if let Some(band) = d.bands.get_mut(i) {
                                band.gain = v;
                            }
                        },
                    ))
                })
                .child(
                    self.draft_input(("edit-eq-q", i), "Q", &band.q, cx, move |d, v| {
                        if let Some(band) = d.bands.get_mut(i) {
                            band.q = v;
                        }
                    }),
                );
        }
        body.child(controls)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("eq-add-band", "Add band")
                            .variant(ButtonVariant::Secondary)
                            .on_click_event(cx.listener(|app, _, _, cx| {
                                if let Some(d) = &mut app.eq.draft {
                                    d.band = d.bands.len();
                                    d.bands.push(flat_band());
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("eq-remove-band", "Remove band")
                            .variant(ButtonVariant::Secondary)
                            .disabled(draft.bands.is_empty())
                            .on_click_event(cx.listener(|app, _, _, cx| {
                                if let Some(d) = &mut app.eq.draft
                                    && d.band < d.bands.len()
                                {
                                    d.bands.remove(d.band);
                                    d.band = d.band.saturating_sub(1);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("eq-cancel-draft", "Cancel")
                            .variant(ButtonVariant::Secondary)
                            .on_click_event(cx.listener(|app, _, _, cx| {
                                if let Some(d) = app.eq.draft.take() {
                                    app.page = d.return_page;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .when_some(preset.err(), |el, error| el.child(error))
    }
}
