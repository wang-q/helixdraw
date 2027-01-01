use crate::{Bounds, Item, font::Font};

/// A resolved page in logical pixels, in back-to-front drawing order.
/// The frame includes any explicit cropping or padding.
#[derive(Clone, Copy, Debug)]
pub struct Drawing<'a> {
    /// Top-level instructions in paint order, starting with the background.
    pub items: &'a [Item],
    /// Supplied frame in logical pixels. Changing it does not move the items.
    pub bounds: Bounds,
    /// The text font used during layout and measurement.
    pub font: &'a Font,
}

impl Drawing<'_> {
    /// Width and height of the supplied frame in logical pixels.
    pub fn size(self) -> (f32, f32) {
        self.bounds.size()
    }
}

/// Check that text can be represented in XML 1.0.
///
/// Pass unescaped text. The first invalid character is reported by code point.
/// This check does not require a font or verify that glyphs are available.
pub fn check_text(text: &str) -> Result<(), String> {
    if let Some(ch) = text.chars().find(|&ch| {
        !matches!(ch, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
    }) {
        return Err(format!(
            "Drawing text cannot contain U+{:04X} (invalid XML character)",
            ch as u32
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_character_limits_apply_to_the_first_invalid_scalar() {
        assert!(check_text("\t\n\r \u{fffd}\u{10000}\u{10ffff}").is_ok());
        for ch in ['\0', '\u{b}', '\u{1f}', '\u{fffe}', '\u{ffff}'] {
            let msg = check_text(&format!("β{ch}\0")).unwrap_err();
            assert!(msg.contains(&format!("U+{:04X}", ch as u32)), "{msg}");
        }
    }

    #[test]
    fn drawing_size_is_independent_of_the_viewport_origin() {
        let bounds = Bounds {
            min: crate::P::new(-7., 3.),
            max: crate::P::new(5., 10.),
        };
        assert_eq!(
            Drawing {
                items: &[],
                bounds,
                font: Font::builtin()
            }
            .size(),
            (12., 7.)
        );
    }
}
