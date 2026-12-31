use crate::api::DirectivityData;

/// Get the available angle range from directivity data
pub fn get_angle_range(directivity_data: &DirectivityData, use_horizontal: bool) -> (f64, f64) {
    let curves = if use_horizontal {
        &directivity_data.horizontal
    } else {
        &directivity_data.vertical
    };

    if curves.is_empty() {
        return (-90.0, 90.0);
    }

    let min_angle = curves.iter().map(|c| c.angle).fold(f64::INFINITY, f64::min);
    let max_angle = curves
        .iter()
        .map(|c| c.angle)
        .fold(f64::NEG_INFINITY, f64::max);

    (min_angle, max_angle)
}

/// Format frequency for display (e.g., 1000 -> "1k", 100 -> "100")
pub fn format_frequency(freq: f64) -> String {
    if freq >= 1000.0 {
        let khz = freq / 1000.0;
        if khz == khz.floor() {
            format!("{}k", khz as i32)
        } else {
            format!("{khz:.1}k")
        }
    } else {
        format!("{}", freq as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_frequency() {
        assert_eq!(format_frequency(100.0), "100");
        assert_eq!(format_frequency(1000.0), "1k");
        assert_eq!(format_frequency(2500.0), "2.5k");
        assert_eq!(format_frequency(10000.0), "10k");
    }
}
