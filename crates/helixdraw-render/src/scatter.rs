//! Resolve each marker batch at its position in a vector document.
use crate::{
    ClipBounds, Font,
    ir::{Item, Markers},
};
use std::borrow::Cow;

#[derive(Default)]
pub(crate) struct Scatter {
    #[cfg(feature = "png")]
    budget: helixdraw_geometry::scatter::RasterBudget,
}

pub(crate) enum Batch<I> {
    Paths(I),
    #[cfg(feature = "png")]
    Image(Option<crate::raster::Raster>),
}

impl Scatter {
    /// Remeasure in the current clip. A host can move a batch after compilation.
    pub(crate) fn export<'a>(
        &mut self,
        batch: &'a Markers,
        font: &'a Font,
        clip: ClipBounds,
    ) -> Result<Batch<impl Iterator<Item = Item> + use<'a>>, Cow<'static, str>> {
        match batch.raster_scale() {
            None => Ok(Batch::Paths(clip.paths(batch, font))),
            #[cfg(not(feature = "png"))]
            Some(_) => Err("Raster scatter requires the `png` feature".into()),
            #[cfg(feature = "png")]
            Some(scale) => {
                let region = self.budget.measure(batch, font, clip, scale)?;
                let image = region
                    .map(|r| crate::raster::paint_scatter(batch, font, r))
                    .transpose()?;
                Ok(Batch::Image(image))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ir::{Bounds, Disks, MarkerKind, P, Paint, Rgba, Style};

    #[test]
    fn vector_export_keeps_partial_disks_in_original_order() {
        let batch = Markers::new(
            vec![P::new(20., 2.), P::new(-0.5, 2.), P::new(3., 4.)],
            MarkerKind::Circles(Box::new(Disks {
                radius: 1.,
                radii: None,
                colors: None,
                style: Style {
                    fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
                    ..Style::default()
                },
            })),
            None,
        );
        let clip = ClipBounds::new(Bounds {
            min: P::new(0., 0.),
            max: P::new(6., 6.),
        });
        let centers = match Scatter::default()
            .export(&batch, Font::builtin(), clip)
            .unwrap()
        {
            Batch::Paths(paths) => paths
                .map(|item| {
                    let Item::Circle { center, .. } = item else {
                        panic!("expected circle")
                    };
                    center
                })
                .collect::<Vec<_>>(),
            #[cfg(feature = "png")]
            Batch::Image(_) => panic!("unexpected rasterization"),
        };
        assert_eq!(centers, &batch.centers()[1..]);
    }
}
