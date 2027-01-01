//! Encode a figure or a sequence of layers as a transparent PNG.
pub use super::raster::{Layer, Raster, rasterize};
use crate::ir::Drawing;

/// Render at a positive integer number of pixels per logical unit.
/// Returns an error for invalid geometry, missing glyphs or oversized images.
pub fn to_png(fig: Drawing<'_>, scale: u32) -> Result<Vec<u8>, String> {
    render(fig, scale, &[Layer::Items(fig.items)])
}

/// Draw layers in order using the figure bounds and font.
pub fn render(
    fig: Drawing<'_>,
    scale: u32,
    layers: &[Layer],
) -> Result<Vec<u8>, String> {
    super::raster::paint(fig.font, fig.bounds, scale, layers, false)?
        .pixels
        .encode_png()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ir::{Bounds, P, font::Font};

    #[test]
    fn scaling_rounds_up_fractional_extents_and_rejects_invalid_dimensions() {
        let page = Drawing {
            items: &[],
            bounds: Bounds {
                min: P::new(-1., 2.),
                max: P::new(1.25, 5.5),
            },
            font: Font::builtin(),
        };
        let bytes = to_png(page, 3).unwrap();
        let pixels = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
        assert_eq!((pixels.width(), pixels.height()), (7, 11));
        assert!(pixels.data().iter().all(|&c| c == 0));
        for scale in [0, u32::MAX] {
            assert!(to_png(page, scale).unwrap_err().contains("dimensions"));
        }
        assert!(
            to_png(
                Drawing {
                    bounds: Bounds::ORIGIN,
                    ..page
                },
                1
            )
            .is_err()
        );
    }
}
