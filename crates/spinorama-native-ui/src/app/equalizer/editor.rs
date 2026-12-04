use super::*;
use crate::app::response_preview::trace;
use crate::eq::Filter;
use crate::types::GenericTrace;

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
    reference: Result<Vec<GenericTrace>, String>,
    reference_label: String,
    _loading: Option<Task<()>>,
    return_page: Page,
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
            Button::new("create-speaker-eq-button", "Create EQ"),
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

    pub(super) fn render_eq_editor(&self, draft: &Draft, cx: &mut Context<Self>) -> Div {
        let preset = draft.preset();
        let i = draft.band;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_lg().child("Speaker EQ"))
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
            let (traces, title) = draft.preview(p);
            body = body.child(self.response_preview(traces, title, cx));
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
                        Button::new("eq-add-band", "Add band").on_click_event(cx.listener(
                            |app, _, _, cx| {
                                if let Some(d) = &mut app.eq.draft {
                                    d.band = d.bands.len();
                                    d.bands.push(flat_band());
                                    cx.notify();
                                }
                            },
                        )),
                    )
                    .child(
                        Button::new("eq-remove-band", "Remove band")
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
                    )
                    .child(
                        Button::new("eq-cancel-draft", "Cancel").on_click_event(cx.listener(
                            |app, _, _, cx| {
                                if let Some(d) = app.eq.draft.take() {
                                    app.page = d.return_page;
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            )
            .when_some(preset.err(), |el, error| el.child(error))
    }
}
