use d3rs::color::D3Color;
use std::collections::HashMap;

/// CEA2034 measurement curve names in standard order
pub const CEA2034_CURVES: &[&str] = &[
    "On Axis",
    "Listening Window",
    "Early Reflections",
    "Sound Power",
    "Early Reflections DI",
    "Sound Power DI",
];

/// Colors for CEA2034 curves (canonical Klippel / Spinorama default palette)
pub fn cea2034_colors() -> HashMap<&'static str, D3Color> {
    let mut colors = HashMap::new();
    colors.insert("On Axis", D3Color::rgb(92, 119, 165)); // Steel blue
    colors.insert("Listening Window", D3Color::rgb(220, 132, 42)); // Amber orange
    colors.insert("Early Reflections", D3Color::rgb(200, 88, 87)); // Muted red
    colors.insert("Sound Power", D3Color::rgb(137, 181, 177)); // Sage teal
    colors.insert("Early Reflections DI", D3Color::rgb(200, 88, 87)); // Same as Early Reflections
    colors.insert("Sound Power DI", D3Color::rgb(137, 181, 177)); // Same as Sound Power
    colors
}
