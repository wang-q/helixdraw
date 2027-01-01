//! Streaming bounds for a stroked outline. A compound path lifts the pen
//! between subpaths; it never joins the end of one to the next start.

use crate::geom::Seg;
use crate::ir::{Bounds, Cap, Join, P, Style};

type Direction = (f64, f64);

fn direction(a: P, b: P) -> Option<Direction> {
    let dx = f64::from(b.x) - f64::from(a.x);
    let dy = f64::from(b.y) - f64::from(a.y);
    let len = dx.hypot(dy);
    (len > 0.).then(|| (dx / len, dy / len))
}

fn include(b: &mut Option<Bounds>, p: P) {
    b.get_or_insert_with(|| Bounds::point(p)).include(p);
}

pub(super) struct Outline {
    half: f32,
    limit: Option<f64>,
    square: bool,
    dashed: bool,
    center: Option<Bounds>,
    corners: Option<Bounds>,
    first: Option<(P, Direction)>,
    last: Option<(P, Direction)>,
}

impl Outline {
    pub(super) fn new(half: f32, limit: Option<f32>) -> Self {
        Self {
            half,
            limit: limit.map(f64::from),
            square: false,
            dashed: false,
            center: None,
            corners: None,
            first: None,
            last: None,
        }
    }

    pub(super) fn stroke(style: &Style) -> Self {
        let mut pen = Self::new(
            style.edge(),
            (style.join == Join::Miter).then_some(style.miterlimit),
        );
        pen.square = style.cap == Cap::Rect;
        pen.dashed = style.dash.is_some();
        pen
    }

    pub(super) fn start(&mut self, p: P) {
        include(&mut self.center, p);
    }

    fn corner(&mut self, p: P, (ux, uy): Direction, (vx, vy): Direction) {
        let Some(limit) = self.limit else { return };
        // Intersection of the outside parallels at unit distance. The
        // magnitude is the miter ratio. A reversal has no finite miter.
        let cross = (ux * vy - uy * vx).abs();
        if cross == 0. {
            return;
        }
        let (dx, dy) = ((ux - vx) / cross, (uy - vy) / cross);
        if dx.hypot(dy) <= limit {
            include(
                &mut self.corners,
                p.shifted(dx as f32 * self.half, dy as f32 * self.half),
            );
        }
    }

    fn cap(&mut self, p: P, (x, y): Direction) {
        for side in [-1., 1.] {
            include(
                &mut self.corners,
                p.shifted(
                    (x - side * y) as f32 * self.half,
                    (y + side * x) as f32 * self.half,
                ),
            );
        }
    }

    pub(super) fn segment(&mut self, seg: Seg) {
        crate::geom::visit_extrema(seg, |p| include(&mut self.center, p));
        if self.half == 0. || (!self.square && self.limit.is_none()) {
            return;
        }
        let (a, start, b, end) = match seg {
            Seg::Line { a, b } => {
                let Some(dir) = direction(a, b) else { return };
                (a, dir, b, dir)
            }
            Seg::Cubic { p0, c1, c2, p3 } => {
                let Some(start) =
                    [c1, c2, p3].into_iter().find_map(|p| direction(p0, p))
                else {
                    return;
                };
                let end = [c2, c1, p0]
                    .into_iter()
                    .find_map(|p| direction(p, p3))
                    .expect("nonconstant cubic");
                (p0, start, p3, end)
            }
            Seg::Arc {
                center,
                r,
                from,
                sweep,
            } => {
                if r == 0. || sweep == 0. {
                    return;
                }
                let at = |angle: f32| {
                    let (sin, cos) = f64::from(angle).to_radians().sin_cos();
                    let sign = f64::from(sweep.signum());
                    (
                        center.shifted(r * cos as f32, r * sin as f32),
                        (-sin * sign, cos * sign),
                    )
                };
                let (a, start) = at(from);
                let (b, end) = at(from + sweep);
                (a, start, b, end)
            }
        };
        if let Some((_, prev)) = self.last {
            self.corner(a, prev, start);
        } else {
            self.first = Some((a, start));
        }
        self.last = Some((b, end));
    }

    pub(super) fn end(&mut self, closed: bool) {
        if let (Some((a, start)), Some((b, end))) = (self.first.take(), self.last.take())
        {
            if closed {
                if let Some(closing) = direction(b, a) {
                    self.corner(b, end, closing);
                    self.corner(a, closing, start);
                } else {
                    self.corner(a, end, start);
                }
            } else if self.square {
                self.cap(a, (-start.0, -start.1));
                self.cap(b, end);
            }
        }
    }

    // Each dash has two more caps, possibly at an interior curve tangent.
    pub(super) fn pad(&self) -> f32 {
        if self.square && self.dashed {
            self.half * std::f32::consts::SQRT_2
        } else {
            self.half
        }
    }

    pub(super) fn bounds(self) -> Option<Bounds> {
        let mut b = self.center?.grow(self.pad());
        if let Some(corners) = self.corners {
            b.include(corners.min);
            b.include(corners.max);
        }
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_miter_limit_applies_to_the_outside_intersection() {
        let o = P::new(3., 7.);
        let mut pen = Outline::new(2., Some(1.4));
        pen.corner(o, (1., 0.), (0., 1.));
        assert!(pen.corners.is_none());
        let mut pen = Outline::new(2., Some(1.5));
        pen.corner(o, (1., 0.), (-1., 0.));
        assert!(pen.corners.is_none());
        pen.corner(o, (1., 0.), (0., 1.));
        assert_eq!(pen.corners, Some(Bounds::point(P::new(5., 5.))));
    }

    #[test]
    fn a_square_cap_projects_beyond_the_axis_padding_on_a_diagonal() {
        let mut pen = Outline::new(5., None);
        pen.square = true;
        pen.segment(Seg::Line {
            a: P::new(0., 0.),
            b: P::new(3., 4.),
        });
        pen.end(false);
        let b = pen.bounds().unwrap();
        assert_eq!(b.min, P::new(-7., -7.));
        assert_eq!(b.max, P::new(10., 11.));
    }

    #[test]
    fn curved_endpoints_use_the_tangent_for_square_caps_and_dashed_padding() {
        let mut pen = Outline::new(1., None);
        pen.square = true;
        let arc = |sweep| Seg::Arc {
            center: P::new(0., 0.),
            r: 4.,
            from: 0.,
            sweep,
        };
        pen.segment(arc(0.));
        assert!(pen.first.is_none());
        pen.segment(arc(-90.));
        assert_eq!(pen.first.unwrap(), (P::new(4., 0.), (0., -1.)));
        let (end, (dx, dy)) = pen.last.unwrap();
        assert!(end.x.abs() < 1e-6 && (end.y + 4.).abs() < 1e-6);
        assert!((dx + 1.).abs() < 1e-6 && dy.abs() < 1e-6);
        pen.end(false);
        assert!(pen.first.is_none() && pen.last.is_none());
        pen.dashed = true;
        assert_eq!(pen.pad(), std::f32::consts::SQRT_2);
    }

    #[test]
    fn explicit_and_implicit_closing_edges_give_the_same_miter_bounds() {
        let a = P::new(0., 0.);
        let b = P::new(4., 0.);
        let c = P::new(0., 4.);
        let triangle = |explicit| {
            let mut pen = Outline::new(1., Some(4.));
            pen.segment(Seg::Cubic {
                p0: a,
                c1: a,
                c2: a,
                p3: a,
            });
            pen.segment(Seg::Line { a, b });
            pen.segment(Seg::Line { a: b, b: c });
            if explicit {
                pen.segment(Seg::Line { a: c, b: a })
            }
            pen.end(true);
            pen.bounds().unwrap()
        };
        let b = triangle(false);
        assert_eq!(b, triangle(true));
        assert!(b.max.x > 6. && b.max.y > 6.);
    }
}
