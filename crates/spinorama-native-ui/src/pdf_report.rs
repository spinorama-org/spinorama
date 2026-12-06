//! One-page PDF measurement reports, generated on-device with a
//! minimal dependency-free PDF 1.4 writer (base-14 Helvetica and
//! vector curve paths) from the same series the CSV/JSON export uses.

// Rust guideline compliant 2026-02-21

use crate::data_export::CurveSeries;

const PAGE_W: f64 = 595.0;
const PAGE_H: f64 = 842.0;
const MARGIN: f64 = 48.0;
const PALETTE: [(f64, f64, f64); 8] = [
    (0.85, 0.20, 0.20),
    (0.10, 0.40, 0.90),
    (0.10, 0.65, 0.25),
    (0.90, 0.55, 0.05),
    (0.55, 0.25, 0.75),
    (0.00, 0.60, 0.65),
    (0.50, 0.35, 0.15),
    (0.90, 0.30, 0.60),
];
const FREQ_MIN: f64 = 20.0;
const FREQ_MAX: f64 = 20_000.0;

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            ' '..='~' => out.push(ch),
            _ => out.push('?'),
        }
    }
    out
}

fn text(out: &mut String, font: &str, size: f64, x: f64, y: f64, value: &str) {
    out.push_str(&format!(
        "BT /{font} {size:.1} Tf {x:.1} {y:.1} Td ({}) Tj ET\n",
        escape(value)
    ));
}

fn plot_stream(series: &[CurveSeries], top: f64) -> (String, f64) {
    let left = MARGIN + 28.0;
    let right = PAGE_W - MARGIN;
    let bottom = top - 330.0;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for curve in series {
        for (x, y) in curve.x.iter().zip(&curve.y) {
            if (FREQ_MIN..=FREQ_MAX).contains(x) && y.is_finite() {
                lo = lo.min(*y);
                hi = hi.max(*y);
            }
        }
    }
    if !lo.is_finite() {
        (lo, hi) = (0.0, 100.0);
    }
    lo = (lo / 5.0).floor() * 5.0;
    hi = (hi / 5.0).ceil() * 5.0;
    if hi - lo < 10.0 {
        hi = lo + 10.0;
    }
    let x_of =
        |f: f64| left + (f.ln() - FREQ_MIN.ln()) / (FREQ_MAX.ln() - FREQ_MIN.ln()) * (right - left);
    let y_of = |v: f64| bottom + (v - lo) / (hi - lo) * (top - bottom);
    let mut out = String::new();
    // Axis box and grid.
    out.push_str("0.75 G 0.5 w ");
    out.push_str(&format!(
        "{left:.1} {bottom:.1} {:.1} {:.1} re S\n",
        right - left,
        top - bottom
    ));
    for f in [
        20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0,
    ] {
        let x = x_of(f);
        out.push_str(&format!("{x:.1} {bottom:.1} m {x:.1} {top:.1} l S\n"));
        let label = if f >= 1000.0 {
            format!("{}k", f as i64 / 1000)
        } else {
            format!("{}", f as i64)
        };
        text(&mut out, "F1", 7.0, x - 6.0, bottom - 10.0, &label);
    }
    let step = if hi - lo > 60.0 { 10.0 } else { 5.0 };
    let mut v = lo;
    while v <= hi + 0.001 {
        let y = y_of(v);
        out.push_str(&format!("{left:.1} {y:.1} m {right:.1} {y:.1} l S\n"));
        text(&mut out, "F1", 7.0, MARGIN, y - 2.0, &format!("{v:.0}"));
        v += step;
    }
    text(
        &mut out,
        "F1",
        8.0,
        (left + right) / 2.0 - 30.0,
        bottom - 22.0,
        "Frequency (Hz)",
    );
    // Curves, clipped to the plot box.
    out.push_str(&format!(
        "q {left:.1} {bottom:.1} {:.1} {:.1} re W n 1 w\n",
        right - left,
        top - bottom
    ));
    for (index, curve) in series.iter().enumerate() {
        let (r, g, b) = PALETTE[index % PALETTE.len()];
        out.push_str(&format!("{r:.2} {g:.2} {b:.2} RG "));
        let mut pen = false;
        for (x, y) in curve.x.iter().zip(&curve.y) {
            if !(FREQ_MIN..=FREQ_MAX).contains(x) || !y.is_finite() {
                pen = false;
                continue;
            }
            out.push_str(&format!(
                "{:.1} {:.1} {} ",
                x_of(*x),
                y_of(*y),
                if pen { "l" } else { "m" }
            ));
            pen = true;
        }
        out.push_str("S\n");
    }
    out.push_str("Q\n");
    (out, bottom - 34.0)
}

/// Builds a one-page measurement report PDF.
pub(crate) fn measurement_report(
    title: &str,
    facts: &[(String, String)],
    series: &[CurveSeries],
) -> Vec<u8> {
    let mut content = String::new();
    let mut y = PAGE_H - MARGIN;
    text(&mut content, "F2", 17.0, MARGIN, y, title);
    y -= 20.0;
    text(
        &mut content,
        "F1",
        10.0,
        MARGIN,
        y,
        "Spinorama measurement report",
    );
    y -= 26.0;
    for (label, value) in facts {
        text(&mut content, "F2", 10.0, MARGIN, y, label);
        text(&mut content, "F1", 10.0, MARGIN + 130.0, y, value);
        y -= 15.0;
    }
    y -= 10.0;
    let (plot, mut legend_y) = plot_stream(series, y);
    content.push_str(&plot);
    for (index, curve) in series.iter().enumerate().take(14) {
        let (r, g, b) = PALETTE[index % PALETTE.len()];
        content.push_str(&format!(
            "{r:.2} {g:.2} {b:.2} RG 1.5 w {MARGIN:.1} {legend_y:.1} m {:.1} {legend_y:.1} l S ",
            MARGIN + 18.0
        ));
        text(
            &mut content,
            "F1",
            9.0,
            MARGIN + 24.0,
            legend_y - 3.0,
            &curve.name,
        );
        legend_y -= 13.0;
    }
    if series.len() > 14 {
        text(
            &mut content,
            "F1",
            9.0,
            MARGIN + 24.0,
            legend_y - 3.0,
            &format!("... and {} more curves", series.len() - 14),
        );
        legend_y -= 13.0;
    }
    text(
        &mut content,
        "F1",
        8.0,
        MARGIN,
        (legend_y - 14.0).max(MARGIN),
        "Generated on-device by the Spinorama native app. Data: spinorama.org (CC BY-NC-SA 4.0 unless otherwise stated)",
    );
    assemble(&content)
}

fn assemble(content: &str) -> Vec<u8> {
    let objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W:.0} {PAGE_H:.0}] \
             /Contents 6 0 R /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> >>"
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".into(),
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
    ];
    let mut pdf: Vec<u8> = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[cfg(test)]
mod tests {
    use super::measurement_report;
    use crate::data_export::CurveSeries;

    fn sample() -> Vec<u8> {
        measurement_report(
            "Test Speaker (asr) CEA2034",
            &[("Curves".into(), "1".into())],
            &[CurveSeries {
                name: "On Axis".into(),
                x: vec![20.0, 100.0, 1_000.0, 20_000.0],
                y: vec![70.0, 85.0, 86.0, 80.0],
            }],
        )
    }

    #[test]
    fn report_is_a_well_formed_pdf() {
        fn find(haystack: &[u8], needle: &[u8]) -> usize {
            haystack
                .windows(needle.len())
                .position(|window| window == needle)
                .unwrap()
        }
        let pdf = sample();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        // Every xref entry must point at its object header.
        let xref_start = find(&pdf, b"\nxref\n") + 1;
        let tail = std::str::from_utf8(&pdf[xref_start..]).unwrap();
        let mut lines = tail.lines();
        lines.next();
        let count: usize = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        lines.next();
        for index in 1..count {
            let offset: usize = lines.next().unwrap()[..10].parse().unwrap();
            assert!(
                pdf[offset..].starts_with(format!("{index} 0 obj").as_bytes()),
                "xref entry {index}"
            );
        }
        // Declared stream length must match the bytes between markers.
        let start = find(&pdf, b"stream\n") + "stream\n".len();
        let end = find(&pdf, b"endstream");
        let length_at = find(&pdf, b"/Length ") + 8;
        let declared: usize = std::str::from_utf8(&pdf[length_at..length_at + 16])
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(declared, end - start);
        let content = std::str::from_utf8(&pdf[start..end]).unwrap();
        assert!(content.contains("Test Speaker \\(asr\\) CEA2034"));
        assert!(content.contains("On Axis"));
    }
}
