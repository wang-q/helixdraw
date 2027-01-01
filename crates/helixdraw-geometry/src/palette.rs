//! Named colors shared by HelixDraw and HelixLang.
//! IR items carry resolved sRGB values.

use crate::ir::Rgba;

/// Looks a palette name up.
pub fn get(name: &str) -> Option<Rgba> {
    let c = match name {
        "bg" => Rgba::rgb(0.016, 0.024, 0.039),
        "accent" => Rgba::rgb(0.45, 0.85, 1.0),
        "warm" => Rgba::rgb(1.0, 0.72, 0.38),
        "text" => text(),
        "text_secondary" => Rgba::rgb(0.72, 0.77, 0.86),
        "text_dim" => Rgba::rgb(0.50, 0.55, 0.65),
        "paper" => Rgba::with_alpha(0.93, 0.95, 0.97, 0.95),
        "match" => Rgba::rgb(0.42, 0.95, 0.68),
        "miss" => Rgba::rgb(1.0, 0.55, 0.45),
        "gap" => Rgba::rgb(0.52, 0.58, 0.70),
        "neutral" => Rgba::rgb(0.075, 0.095, 0.130),
        // Background for empty cells.
        "unfilled" => Rgba::rgb(0.045, 0.055, 0.072),
        "positive" => Rgba::rgb(0.10, 0.50, 0.58),
        "negative" => Rgba::rgb(0.52, 0.20, 0.25),
        "cold" => Rgba::rgb(0.09, 0.13, 0.20),
        "hot" => Rgba::rgb(0.95, 0.58, 0.30),
        "track" => Rgba::with_alpha(0.45, 0.85, 1.0, 0.16),
        "border" => Rgba::with_alpha(0.7, 0.85, 1.0, 0.16),
        // Nucleotide colors in U, C, A, G order.
        "base_u" => Rgba::rgb(0.62, 0.45, 0.92),
        "base_c" => Rgba::rgb(0.35, 0.62, 0.95),
        "base_a" => Rgba::rgb(0.95, 0.60, 0.30),
        "base_g" => Rgba::rgb(0.35, 0.80, 0.52),
        // Colors for residue groups.
        "group_nonpolar" => Rgba::rgb(0.90, 0.74, 0.36),
        "group_polar" => Rgba::rgb(0.38, 0.76, 0.80),
        "group_acidic" => Rgba::rgb(0.92, 0.48, 0.42),
        "group_basic" => Rgba::rgb(0.56, 0.56, 0.96),
        // Light tint used for mixing.
        "lift" => Rgba::rgb(0.98, 0.99, 1.0),
        "none" => return None,
        _ => return None,
    };
    Some(c)
}

/// Default foreground color for text and formulas.
pub fn text() -> Rgba {
    Rgba::rgb(0.95, 0.97, 1.0)
}

/// Palette names in the order used by the host.
pub const NAMES: [&str; 28] = [
    "bg",
    "accent",
    "warm",
    "text",
    "text_secondary",
    "text_dim",
    "paper",
    "match",
    "miss",
    "gap",
    "neutral",
    "unfilled",
    "positive",
    "negative",
    "cold",
    "hot",
    "track",
    "border",
    "base_u",
    "base_c",
    "base_a",
    "base_g",
    "group_nonpolar",
    "group_polar",
    "group_acidic",
    "group_basic",
    "lift",
    "none",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// `NAMES` is what the compiler's "did you mean" hints and the docs page
    /// list, so it has to be the whole accepted set: a name in `get` but not
    /// here is a colour nobody can discover, and a name here that `get` drops
    /// is dead documentation.
    ///
    /// The colour *values* are this crate's defaults; this only checks that the
    /// list and the lookup agree.
    #[test]
    fn every_listed_name_resolves_and_none_of_them_repeat() {
        let mut seen = std::collections::HashSet::new();
        assert_eq!(get("unknown"), None);
        for name in NAMES {
            assert!(seen.insert(name), "`{name}` appears twice in NAMES");
            if name == "none" {
                assert!(
                    get(name).is_none(),
                    "`none` means \"draw nothing\" and must not have a color"
                );
            } else {
                assert!(
                    get(name).is_some(),
                    "`{name}` is listed in NAMES but `get` does not resolve it"
                );
            }
        }
    }
}
