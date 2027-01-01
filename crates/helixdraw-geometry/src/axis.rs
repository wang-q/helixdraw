//! Axis positions and tick spacing shared by chart and terminal output.

/// Fraction along a validated linear axis, before output-specific rounding.
pub fn fraction(v: f64, [lo, hi]: [f64; 2]) -> f64 {
    (v - lo) / (hi - lo)
}

#[test]
fn reversed_limits_preserve_extrapolation() {
    for (v, expected) in [(8., 0.), (5., 0.25), (-4., 1.), (-7., 1.25)] {
        assert_eq!(fraction(v, [8., -4.]), expected);
    }
}

#[test]
fn euro_thresholds() {
    for (raw, want) in [(0.14, 0.1), (1.5, 2.), (3., 5.), (7., 10.), (20., 20.)] {
        assert_eq!(nice(raw), want);
    }
}

// TikZ datavisualization's "euro about strategy".
/// Round a positive tick interval to 1, 2, 5 or 10 times a power of ten.
/// The cutoffs within a decade are 1.5, 3 and 7.
pub fn nice(raw: f64) -> f64 {
    let power = 10f64.powf(raw.log10().floor());
    let m = raw / power;
    power
        * if m < 1.5 {
            1.
        } else if m < 3. {
            2.
        } else if m < 7. {
            5.
        } else {
            10.
        }
}
