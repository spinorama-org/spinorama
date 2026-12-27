pub(super) use crate::types::PlotSection as SpinoramaSection;

pub(super) fn initial_section() -> SpinoramaSection {
    #[cfg(target_family = "wasm")]
    let requested = gpui_miniapp::web_query_param("section");
    #[cfg(not(target_family = "wasm"))]
    let requested = std::env::var("SPINORAMA_SHOWCASE_SECTION").ok();
    requested
        .and_then(|name| {
            let key = name.to_ascii_lowercase();
            match key.as_str() {
                "overview" | "cea-2034" | "cea2034" => Some(SpinoramaSection::CEA2034),
                "dispersion" | "contour" => Some(SpinoramaSection::Contour),
                _ => SpinoramaSection::all()
                    .into_iter()
                    .find(|s| slug(s.label()) == key || s.label().eq_ignore_ascii_case(&name)),
            }
        })
        .unwrap_or_default()
}

/// Emit the browser gallery inventory and the native fixture matrix.
#[cfg(not(target_family = "wasm"))]
pub(super) fn visual_manifest_json() -> String {
    use crate::visual_matrix::{BROWSER_VIEWPORTS, native_captures};
    use serde_json::json;

    let mut browser_captures = Vec::new();
    for section in SpinoramaSection::all() {
        let section_slug = if section == SpinoramaSection::CEA2034 {
            "cea-2034".into()
        } else {
            slug(section.label())
        };
        for viewport in BROWSER_VIEWPORTS {
            browser_captures.push(json!({
                "id": format!("{section_slug}-{}", viewport.id),
                "group": "Spinorama",
                "section": section_slug,
                "section_label": section.label(),
                "viewport_id": viewport.id,
                "viewport_label": viewport.label,
                "width": viewport.width,
                "height": viewport.height,
                "scale_factor": viewport.scale_factor,
            }));
        }
    }
    serde_json::to_string_pretty(&json!({
        "schema_version": 1,
        "report_type": "spinorama-native-ui-visual-capture-manifest",
        "crate_name": "spinorama-native-ui",
        "crate_version": env!("CARGO_PKG_VERSION"),
        "viewports": BROWSER_VIEWPORTS,
        "captures": browser_captures,
        "native_captures": native_captures(),
    }))
    .expect("manifest contains serializable values")
}

fn slug(label: &str) -> String {
    let mut output = String::new();
    let mut pending_dash = false;
    for character in label.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_dash && !output.is_empty() {
                output.push('-');
            }
            output.push(character.to_ascii_lowercase());
            pending_dash = false;
        } else {
            pending_dash = true;
        }
    }
    output
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn visual_manifest_covers_every_section_and_viewport() {
        let manifest: serde_json::Value = serde_json::from_str(&visual_manifest_json()).unwrap();
        let browser = manifest["captures"].as_array().unwrap();
        assert_eq!(browser.len(), SpinoramaSection::all().len() * 2);
        for expected in ["cea-2034-desktop", "3d-surface-narrow"] {
            assert!(browser.iter().any(|capture| capture["id"] == expected));
        }
        let native = manifest["native_captures"].as_array().unwrap();
        let ids: std::collections::BTreeSet<_> = native
            .iter()
            .map(|capture| capture["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), native.len());
        for screen in [
            "speaker-detail",
            "compare",
            "compare-paired",
            "contour",
            "statistics",
            "headphone-detail",
            "saved-picture",
            "missing-picture",
        ] {
            for viewport in ["desktop", "narrow"] {
                for theme in ["light", "dark"] {
                    for text in ["standard", "large"] {
                        assert!(ids.contains(
                            format!("native-{screen}-{viewport}-{theme}-{text}").as_str()
                        ));
                    }
                }
            }
        }
        for viewport in [
            "phone-small",
            "narrow",
            "landscape",
            "tablet-portrait",
            "tablet-landscape",
            "desktop-wide",
        ] {
            for screen in [
                "browse",
                "measurement-picker",
                "import-preview",
                "settings-charts",
                "statistics-configure",
            ] {
                assert!(
                    ids.contains(format!("native-{screen}-{viewport}-light-standard").as_str())
                );
            }
        }
        assert!(ids.contains("native-cea2034-landscape-dark-large"));
        assert!(ids.contains("native-contour-landscape-dark-large"));
        for screen in [
            "compare-difference",
            "compare-difference-values",
            "compare-partial-pair",
            "headphone-picker",
        ] {
            for viewport in ["desktop", "narrow", "landscape"] {
                for theme in ["light", "dark"] {
                    for text in ["standard", "large"] {
                        assert!(ids.contains(
                            format!("native-{screen}-{viewport}-{theme}-{text}").as_str()
                        ));
                    }
                }
            }
        }
    }
}
