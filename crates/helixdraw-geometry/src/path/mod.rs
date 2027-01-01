//! Arrow tips and markers attached to paths.

pub mod mark;
pub mod tips;

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{
        Font, P, bounds_of, geom,
        ir::{Arrow, Style},
    };

    #[test]
    fn centered_marks_and_unshortened_arrowheads_share_the_path_endpoints() {
        let path = geom::Path {
            segs: vec![geom::Seg::Line {
                a: P::new(2., 1.),
                b: P::new(32., 41.),
            }],
            closed: false,
        };
        let ends = geom::arrow_ends(&path).unwrap();
        let style = Style {
            arrow: Arrow::Both,
            width: 1.,
            ..Style::default()
        };
        for (which, end, position) in
            [(Arrow::Start, ends.start, 0.), (Arrow::End, ends.end, 1.)]
        {
            let circle =
                mark::shape("circle", mark::Position::Fraction(position)).unwrap();
            let mark = mark::place(&path, &style, &[circle], 1.).unwrap();
            let bounds = bounds_of(&mark.items, Font::builtin()).unwrap();
            let seats = tips::seats(&path, end, which, 0., &style);
            let [(_, seat)] = seats.as_slice() else {
                panic!()
            };
            assert!((bounds.min.x + bounds.max.x - 2. * seat.at.x).abs() < 1e-4);
            assert!((bounds.min.y + bounds.max.y - 2. * seat.at.y).abs() < 1e-4);
            assert_eq!(seat.dir, end.dir);
        }
    }
}
