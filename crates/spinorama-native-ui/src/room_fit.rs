//! Room-fit analysis: given a rectangular room, a listening
//! distance and a speaker's bass extension/sensitivity from the
//! catalogue, estimate modal behaviour and achievable level at the
//! seat. Native-only companion to the catalogue data.

// Rust guideline compliant 2026-02-21

pub(crate) mod bass;

const SPEED_OF_SOUND: f64 = 343.0;
const MODE_CEILING_HZ: f64 = 300.0;
const PILE_UP_HZ: f64 = 3.0;
/// Reference-level playback: 85 dB average with 20 dB peaks.
const PEAK_TARGET_DB: f64 = 105.0;

#[derive(Clone, Copy)]
pub(crate) struct RoomInput {
    pub(crate) length_m: f64,
    pub(crate) width_m: f64,
    pub(crate) height_m: f64,
    pub(crate) distance_m: f64,
    pub(crate) rt60_s: f64,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SpeakerFit {
    pub(crate) f3_hz: Option<f64>,
    pub(crate) sensitivity_db: Option<f64>,
    pub(crate) max_spl_db: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModeKind {
    Axial,
    Tangential,
    Oblique,
}

impl ModeKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Axial => "axial",
            Self::Tangential => "tangential",
            Self::Oblique => "oblique",
        }
    }
}

pub(crate) struct RoomAnalysis {
    pub(crate) volume_m3: f64,
    pub(crate) schroeder_hz: f64,
    /// (frequency, dimension) axial modes sorted by frequency.
    #[cfg(test)]
    pub(crate) modes: Vec<(f64, &'static str)>,
    /// Combined axial, tangential, and oblique modes up to 250 Hz sorted by frequency.
    pub(crate) detailed_modes: Vec<(f64, ModeKind, String)>,
    #[cfg(test)]
    pub(crate) pile_ups: Vec<String>,
    #[cfg(test)]
    pub(crate) spl_at_seat_1w: Option<f64>,
    #[cfg(test)]
    pub(crate) watts_for_peaks: Option<f64>,
    pub(crate) verdicts: Vec<String>,
}

fn axial_modes(dimension_m: f64, label: &'static str, out: &mut Vec<(f64, &'static str)>) {
    if dimension_m <= 0.0 {
        return;
    }
    let mut n = 1;
    loop {
        let f = f64::from(n) * SPEED_OF_SOUND / (2.0 * dimension_m);
        if f > MODE_CEILING_HZ {
            break;
        }
        out.push((f, label));
        n += 1;
    }
}

pub(crate) fn analyze(room: RoomInput, speaker: SpeakerFit) -> RoomAnalysis {
    let volume = room.length_m * room.width_m * room.height_m;
    let schroeder = if volume > 0.0 {
        2000.0 * (room.rt60_s / volume).sqrt()
    } else {
        0.0
    };
    let mut modes = Vec::new();
    axial_modes(room.length_m, "length", &mut modes);
    axial_modes(room.width_m, "width", &mut modes);
    axial_modes(room.height_m, "height", &mut modes);
    modes.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut detailed_modes = Vec::new();
    let max_n = |d: f64| -> u32 {
        if d <= 0.0 {
            0
        } else {
            ((2.0 * d * 250.0 / SPEED_OF_SOUND).floor() as u32).min(8)
        }
    };
    let (nl, nw, nh) = (
        max_n(room.length_m),
        max_n(room.width_m),
        max_n(room.height_m),
    );
    for l in 0..=nl {
        for w in 0..=nw {
            for h in 0..=nh {
                let nonzero = u8::from(l > 0) + u8::from(w > 0) + u8::from(h > 0);
                if nonzero == 0 {
                    continue;
                }
                let term = (f64::from(l) / room.length_m).powi(2)
                    + (f64::from(w) / room.width_m).powi(2)
                    + (f64::from(h) / room.height_m).powi(2);
                let f = 0.5 * SPEED_OF_SOUND * term.sqrt();
                if f > 250.0 {
                    continue;
                }
                let kind = match nonzero {
                    1 => ModeKind::Axial,
                    2 => ModeKind::Tangential,
                    _ => ModeKind::Oblique,
                };
                detailed_modes.push((f, kind, format!("({l},{w},{h})")));
            }
        }
    }
    detailed_modes.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut pile_ups = Vec::new();
    for pair in modes.windows(2) {
        if pair[1].0 - pair[0].0 <= PILE_UP_HZ && pair[0].1 != pair[1].1 {
            pile_ups.push(format!(
                "{:.0} Hz ({} + {})",
                pair[0].0, pair[0].1, pair[1].1
            ));
        }
    }

    let spl_at_seat_1w = speaker
        .sensitivity_db
        .map(|sensitivity| sensitivity - 20.0 * room.distance_m.max(0.1).log10());
    let watts_for_peaks = spl_at_seat_1w.map(|spl| 10f64.powf((PEAK_TARGET_DB - spl) / 10.0));

    let mut verdicts = Vec::new();
    if let Some(f3) = speaker.f3_hz
        && let Some(&(lowest, _)) = modes.first()
    {
        if f3 < lowest {
            verdicts.push(format!(
                "Bass (-3 dB at {f3:.0} Hz) extends below the first room mode \
                     ({lowest:.0} Hz): expect strong room gain in the pressure zone."
            ));
        } else if f3 < schroeder {
            verdicts.push(format!(
                "Bass (-3 dB at {f3:.0} Hz) reaches into the modal region \
                     (below {schroeder:.0} Hz): placement and EQ will shape the low end."
            ));
        } else {
            verdicts.push(format!(
                "Bass rolls off at {f3:.0} Hz, above the modal region \
                     ({schroeder:.0} Hz): add a subwoofer for the bottom octave."
            ));
        }
    }
    if !pile_ups.is_empty() {
        verdicts.push(format!(
            "Coincident modes at {}: expect a pronounced peak there. \
             Unequal room dimensions or EQ help.",
            pile_ups.join(", ")
        ));
    }
    if let Some(max_spl) = speaker.max_spl_db {
        let seat_max = max_spl - 20.0 * room.distance_m.max(0.1).log10() + 3.0;
        verdicts.push(format!(
            "Estimated stereo pair max output at {:.1} m is ~{seat_max:.0} dB SPL \
             (from {max_spl:.0} dB @ 1 m spec, +3 dB pair gain).",
            room.distance_m
        ));
    } else if let (Some(spl), Some(watts)) = (spl_at_seat_1w, watts_for_peaks) {
        verdicts.push(format!(
            "At {:.1} m the direct sound is {spl:.0} dB with 1 W; \
             reference-level peaks ({PEAK_TARGET_DB:.0} dB) need about {watts:.0} W \
             per channel (2.83 V sensitivity, 8 ohm assumption; ~{:.0} W/ch for a stereo pair).",
            room.distance_m,
            watts * 0.5
        ));
        if watts > 250.0 {
            verdicts.push(
                "That is a lot of power for most amplifiers: sit closer or pick a \
                 more sensitive speaker for reference-level playback."
                    .to_owned(),
            );
        }
    }

    RoomAnalysis {
        volume_m3: volume,
        schroeder_hz: schroeder,
        #[cfg(test)]
        modes,
        detailed_modes,
        #[cfg(test)]
        pile_ups,
        #[cfg(test)]
        spl_at_seat_1w,
        #[cfg(test)]
        watts_for_peaks,
        verdicts,
    }
}

#[cfg(test)]
mod tests {
    use super::{RoomInput, SpeakerFit, analyze};

    fn room(length: f64, width: f64, height: f64) -> RoomInput {
        RoomInput {
            length_m: length,
            width_m: width,
            height_m: height,
            distance_m: 3.0,
            rt60_s: 0.4,
        }
    }

    #[test]
    fn first_modes_follow_half_wavelength() {
        let analysis = analyze(room(5.0, 4.0, 2.5), SpeakerFit::default());
        // 343 / (2*5) = 34.3 Hz is the lowest axial mode.
        assert!((analysis.modes[0].0 - 34.3).abs() < 0.2);
        assert_eq!(analysis.modes[0].1, "length");
        assert!((analysis.volume_m3 - 50.0).abs() < 0.01);
        // Schroeder: 2000 * sqrt(0.4/50) ~= 179 Hz.
        assert!((analysis.schroeder_hz - 179.0).abs() < 2.0);
    }

    #[test]
    fn cube_rooms_pile_up_modes() {
        let analysis = analyze(room(3.43, 3.43, 3.43), SpeakerFit::default());
        assert!(!analysis.pile_ups.is_empty());
        assert!(
            analysis
                .verdicts
                .iter()
                .any(|verdict| verdict.contains("Coincident"))
        );
    }

    #[test]
    fn spl_and_power_scale_with_distance() {
        let near = analyze(
            RoomInput {
                distance_m: 1.0,
                ..room(5.0, 4.0, 2.5)
            },
            SpeakerFit {
                f3_hz: Some(40.0),
                sensitivity_db: Some(86.0),
                max_spl_db: None,
            },
        );
        assert!((near.spl_at_seat_1w.unwrap() - 86.0).abs() < 0.01);
        // 105 - 86 = 19 dB -> ~79 W.
        assert!((near.watts_for_peaks.unwrap() - 79.4).abs() < 1.0);
        let far = analyze(
            RoomInput {
                distance_m: 4.0,
                ..room(5.0, 4.0, 2.5)
            },
            SpeakerFit {
                f3_hz: Some(40.0),
                sensitivity_db: Some(86.0),
                max_spl_db: None,
            },
        );
        // 4x distance: -12 dB.
        assert!((far.spl_at_seat_1w.unwrap() - 74.0).abs() < 0.1);
    }

    #[test]
    fn tangential_and_oblique_modes_are_computed_and_sorted() {
        let analysis = analyze(room(5.0, 4.0, 2.5), SpeakerFit::default());
        assert!(
            analysis
                .detailed_modes
                .iter()
                .any(|(_, k, _)| *k == super::ModeKind::Tangential)
        );
        assert!(
            analysis
                .detailed_modes
                .iter()
                .any(|(_, k, _)| *k == super::ModeKind::Oblique)
        );
        assert!(
            analysis
                .detailed_modes
                .windows(2)
                .all(|w| w[0].0 <= w[1].0)
        );
    }
}
