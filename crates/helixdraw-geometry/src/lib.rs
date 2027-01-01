//! Geometry and measurement of resolved drawing instructions.
pub mod axis;
pub mod bounds;
pub mod geom;
pub mod palette;
mod path;
pub mod scatter;
pub mod units;

pub use bounds::bounds_of;
pub use font::Font;
pub use helixdraw_ir as ir;
pub use ir::{Bounds, P, Seg, Subpath, font};
pub use path::{mark, tips};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_circles_have_the_same_bounds_as_their_individual_ir_items() {
        use ir::{Disks, Item, Paint, Style};
        let font = Font::builtin();
        let disks = Disks {
            radius: 1.,
            radii: Some(vec![2., 4.]),
            colors: None,
            style: Style {
                fill: Some(Paint::Solid(palette::text())),
                ..Style::default()
            },
        };
        let centers = vec![P::new(-8., 2.), P::new(10., -4.)];
        let items = [disks.at(centers[0], 0), disks.at(centers[1], 1)];
        let batch = scatter::circles(centers, Box::new(disks), None);
        let bounds = bounds_of(std::slice::from_ref(&batch), font).unwrap();
        assert_eq!(bounds, bounds_of(&items, font).unwrap());
        let Item::Markers(mut points) = batch else {
            panic!()
        };
        scatter::translate(&mut points, P::new(3., 1.));
        let moved = bounds_of(&[Item::Markers(points)], font).unwrap();
        assert_eq!(moved.min, bounds.min.shifted(3., 1.));
        assert_eq!(moved.max, bounds.max.shifted(3., 1.));
    }
}
