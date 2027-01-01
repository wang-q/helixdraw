//! Segment intersections in parameter space, independent of arc-length sampling.
use super::{P, Seg, extrema};

// Roundoff at shared extrema must not separate two touching hulls.
const EPS: f64 = 1e-12;
type Point = [f64; 2];
type Cubic = [Point; 4];

fn point(p: P) -> Point {
    [p.x.into(), p.y.into()]
}
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] * (1. - t) + b[0] * t, a[1] * (1. - t) + b[1] * t]
}

fn split([a, b, c, d]: Cubic, t: f64) -> (Cubic, Cubic) {
    let (ab, bc, cd) = (lerp(a, b, t), lerp(b, c, t), lerp(c, d, t));
    let (u, v) = (lerp(ab, bc, t), lerp(bc, cd, t));
    let m = lerp(u, v, t);
    ([a, ab, u, m], [m, v, cd, d])
}

fn cuts(values: [f64; 4]) -> Vec<f64> {
    let mut ts = vec![0., 1.];
    ts.extend(extrema(values));
    ts.sort_by(f64::total_cmp);
    ts.dedup();
    ts
}

const OVERLAP: &str = "Curves overlap: there is no isolated intersection";

// CeTZ line-cubic-intersections: intersect the supporting line first,
// then discard roots outside the finite segment.
fn line_curve(
    a: P,
    b: P,
    c: Cubic,
    emit: &mut impl FnMut(f64, f64, P),
) -> Result<(), &'static str> {
    let a = point(a);
    let dir = sub(point(b), a);
    let len = dir[0].hypot(dir[1]);
    if len == 0. {
        return Ok(());
    }
    let axis = usize::from(dir[1].abs() > dir[0].abs());
    let along = |p: Point| (p[axis] - a[axis]) / dir[axis];
    let distance = |p: Point| cross(dir, sub(p, a)) / len;
    let ds = c.map(distance);
    // All control points on one side imply the entire cubic is on that side.
    if ds.iter().all(|&d| d > EPS) || ds.iter().all(|&d| d < -EPS) {
        return Ok(());
    }
    let at = |t| split(c, t).0[3];
    if ds.iter().all(|&d| d == 0.) {
        let ts = cuts(c.map(along));
        let mut touch = None;
        for w in ts.windows(2) {
            let (u, v) = (along(at(w[0])), along(at(w[1])));
            if u.min(v).max(0.) < u.max(v).min(1.) {
                return Err(OVERLAP);
            }
        }
        for t in ts {
            let p = at(t);
            let s = along(p);
            if (0.0..=1.0).contains(&s) {
                touch = Some((s, t, p))
            }
        }
        if let Some((s, t, p)) = touch {
            emit(s, t, P::new(p[0] as f32, p[1] as f32))
        }
        return Ok(());
    }
    // Once an extremum is on the line, roundoff there must not also
    // introduce a sign change in each adjacent monotone interval.
    // Interpolate the signed distances together with their magnitudes.
    // A distant control should not loosen the tolerance at a nearby endpoint.
    let distances = ds.map(|d| [d, d.abs()]);
    let offset = |t| {
        let [d, scale] = split(distances, t).0[3];
        if d.abs() <= 8. * f64::EPSILON * scale {
            0.
        } else {
            d
        }
    };
    for t in isolated_roots(&cuts(ds), EPS, offset) {
        let p = at(t);
        let s = along(p);
        if (-EPS..=1. + EPS).contains(&s) {
            emit(s.clamp(0., 1.), t, P::new(p[0] as f32, p[1] as f32))
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Piece {
    curve: Cubic,
    start: f64,
    end: f64,
}

impl Piece {
    fn mid(self) -> f64 {
        (self.start + self.end) * 0.5
    }
    fn halves(self) -> [Self; 2] {
        let (l, r) = split(self.curve, 0.5);
        [
            Self {
                curve: l,
                start: self.start,
                end: self.mid(),
            },
            Self {
                curve: r,
                start: self.mid(),
                end: self.end,
            },
        ]
    }
}

// Split at extrema so the endpoints bound each coordinate exactly.
fn monotone(c: Cubic) -> Vec<Piece> {
    let mut ts = cuts(c.map(|p| p[0]));
    ts.extend(extrema(c.map(|p| p[1])));
    ts.sort_by(f64::total_cmp);
    ts.dedup();
    let mut rest = c;
    ts.windows(2)
        .map(|w| {
            let (piece, next) = split(rest, (w[1] - w[0]) / (1. - w[0]));
            rest = next;
            Piece {
                curve: piece,
                start: w[0],
                end: w[1],
            }
        })
        .collect()
}

fn span(c: Cubic) -> f64 {
    let d = sub(c[3], c[0]);
    d[0].abs().max(d[1].abs())
}

// Also separate by chord normals: two nearly parallel diagonals can have
// overlapping axis-aligned boxes long after their control hulls separate.
fn separated(a: Cubic, b: Cubic) -> bool {
    let d = sub(a[3], a[0]);
    let project = |p| cross(d, sub(p, a[0]));
    let (u, v) = (project(a[1]), project(a[2]));
    let lo = u.min(v).min(0.) - EPS * span(a);
    let hi = u.max(v).max(0.) + EPS * span(a);
    b.iter().all(|&p| project(p) < lo) || b.iter().all(|&p| project(p) > hi)
}

fn curve_curve(
    a: Cubic,
    b: Cubic,
    emit: &mut impl FnMut(f64, f64, P),
) -> Result<(), &'static str> {
    if a == b || a.iter().eq(b.iter().rev()) {
        return Err(OVERLAP);
    }
    // Reject disjoint control boxes before allocating pieces for this pair.
    for i in 0..2 {
        let range = |curve: Cubic| {
            curve
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[i]), hi.max(p[i]))
                })
        };
        let ((al, ah), (bl, bh)) = (range(a), range(b));
        if al > bh || bl > ah {
            return Ok(());
        }
    }
    let (aa, bb) = (monotone(a), monotone(b));
    let mut stack = vec![];
    for &u in &aa {
        for &v in &bb {
            stack.push((u, v, 0));
        }
    }
    let mut remaining = 65536;
    while let Some((first, second, depth)) = stack.pop() {
        let (u, v) = (first.curve, second.curve);
        if remaining == 0 || depth > 128 {
            return Err(
                "Possible curve overlap or unresolved intersection: subdivision limit reached",
            );
        }
        remaining -= 1;
        if (0..2).any(|i| {
            u[0][i].min(u[3][i]) > v[0][i].max(v[3][i]) + EPS
                || v[0][i].min(v[3][i]) > u[0][i].max(u[3][i]) + EPS
        }) || separated(u, v)
            || separated(v, u)
        {
            continue;
        }
        let (su, sv) = (span(u), span(v));
        if su.max(sv) <= 1e-7 {
            let p = lerp(lerp(u[0], u[3], 0.5), lerp(v[0], v[3], 0.5), 0.5);
            emit(first.mid(), second.mid(), P::new(p[0] as f32, p[1] as f32));
        } else if su > sv {
            for half in first.halves() {
                stack.push((half, second, depth + 1))
            }
        } else {
            for half in second.halves() {
                stack.push((first, half, depth + 1))
            }
        }
    }
    Ok(())
}

// The roots of a derivative partition [0,1] into monotone intervals.
// Test every cut directly: a tangent or an endpoint may never change sign.
fn isolated_roots(cuts: &[f64], tolerance: f64, eval: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut roots = Vec::new();
    let mut prev = 0.;
    let mut left = eval(prev);
    if left.abs() <= tolerance {
        roots.push(prev);
    }
    for end in cuts.iter().copied().chain([1.]) {
        if end <= prev {
            continue;
        }
        let right = eval(end);
        if left.abs() > tolerance
            && right.abs() > tolerance
            && left.is_sign_negative() != right.is_sign_negative()
        {
            let (mut lo, mut hi) = (prev, end);
            for _ in 0..60 {
                let mid = (lo + hi) * 0.5;
                if mid == lo || mid == hi {
                    break;
                }
                if eval(mid).is_sign_negative() == left.is_sign_negative() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            roots.push((lo + hi) * 0.5);
        }
        if right.abs() <= tolerance {
            roots.push(end);
        }
        prev = end;
        left = right;
    }
    roots
}

// Scalar Bernstein polynomial of degree at most five. Differentiation
// needs only adjacent differences; the constant multiplier drops out.
fn stationary_roots(coeff: &[f64]) -> Vec<f64> {
    if coeff.len() < 2 || coeff.iter().all(|&x| x > 0.) || coeff.iter().all(|&x| x < 0.)
    {
        return Vec::new();
    }
    let mut delta = [0.; 5];
    for (d, w) in delta.iter_mut().zip(coeff.windows(2)) {
        *d = w[1] - w[0];
    }
    let cuts = stationary_roots(&delta[..coeff.len() - 1]);
    let scale = coeff.iter().map(|x| x.abs()).fold(0., f64::max);
    isolated_roots(&cuts, scale * 64. * f64::EPSILON, |t| {
        let mut work = [0.; 6];
        work[..coeff.len()].copy_from_slice(coeff);
        for n in (1..coeff.len()).rev() {
            for i in 0..n {
                work[i] = work[i] * (1. - t) + work[i + 1] * t;
            }
        }
        work[0]
    })
}

/// Positions have already passed through the single-precision drawing
/// transform. Absorb its rounding at a tangency, bounded to one tenth of
/// the spatial tolerance for merging repeated hits. A long segment alone
/// must not increase this tolerance.
pub fn rim_roundoff(center: P, r: f32) -> f64 {
    let scale = center.x.abs().max(center.y.abs()).max(r);
    (2. * f64::from(f32::EPSILON) * f64::from(scale)).min(1e-4)
}

/// Intersect in the line's orthonormal frame. Forming a quadratic
/// discriminant instead loses the whole chord on long segments. A tangent
/// emits one contact, including at an endpoint.
pub fn circle_line(center: P, radius: f32, a: P, b: P, mut emit: impl FnMut(P)) -> f32 {
    let c = point(center);
    let d = sub(point(a), c);
    let e = sub(point(b), point(a));
    let length = e[0].hypot(e[1]);
    if length == 0. {
        return d[0].hypot(d[1]) as f32;
    }
    let (ux, uy) = (e[0] / length, e[1] / length);
    let foot = -(d[0] * ux + d[1] * uy);
    let normal = cross(e, d) / length;
    let h = normal.abs();
    let r = f64::from(radius);
    let tolerance = rim_roundoff(center, radius);
    if h <= r + tolerance {
        let half = if r - h <= tolerance {
            0.
        } else {
            ((r - h) * (r + h)).sqrt()
        };
        // Retain endpoint snapping, without extending a long segment
        // by a macroscopic distance.
        let tolerance = (length * 1e-5).min(1e-4);
        for offset in [-half, half] {
            let along = foot + offset;
            if along >= -tolerance && along <= length + tolerance {
                emit(if along <= 0. {
                    a
                } else if along >= length {
                    b
                } else {
                    P::new(
                        (c[0] - normal * uy + offset * ux) as f32,
                        (c[1] + normal * ux + offset * uy) as f32,
                    )
                });
                if half == 0. {
                    break;
                }
            }
        }
    }
    h.hypot(foot - foot.clamp(0., length)) as f32
}

/// Return the nearest distance and emit circle hits in cubic parameter
/// order. Form the degree-five derivative of squared distance directly as
/// a product of Bernstein polynomials; evaluate distance on the original
/// curve, avoiding cancellation in the degree-six power basis.
pub fn circle_cubic(
    center: P,
    radius: f32,
    controls: [P; 4],
    mut emit: impl FnMut(P),
) -> f32 {
    let c = point(center);
    let curve = controls.map(|p| sub(point(p), c));
    let r = f64::from(radius);
    let mut d = [0.; 6];
    for (i, [x, y]) in curve.into_iter().enumerate() {
        for (j, w) in curve.windows(2).enumerate() {
            let [u, v] = sub(w[1], w[0]);
            let weight = [1., 3., 3., 1.][i] * [1., 2., 1.][j]
                / [1., 5., 10., 10., 5., 1.][i + j];
            d[i + j] += weight * (x * u + y * v);
        }
    }
    let cuts = stationary_roots(&d);
    let at = |t| split(curve, t).0[3];
    let dist = |t| {
        let [x, y] = at(t);
        x.hypot(y)
    };
    let nearest = cuts
        .iter()
        .copied()
        .map(dist)
        .fold(dist(0.).min(dist(1.)), f64::min);
    let scale = curve.into_iter().map(|[x, y]| x.hypot(y)).fold(r, f64::max);
    let tolerance = rim_roundoff(center, radius).max(scale * 64. * f64::EPSILON);
    for t in isolated_roots(&cuts, tolerance, |t| dist(t) - r) {
        let [x, y] = at(t);
        emit(P::new((x + c[0]) as f32, (y + c[1]) as f32));
    }
    nearest as f32
}

/// Emits segment parameters in input order and the shared point. Adjacent
/// pieces may report the same vertex, merged by the path-level caller.
pub fn crossings(
    a: Seg,
    b: Seg,
    mut emit: impl FnMut(f64, f64, P),
) -> Result<(), &'static str> {
    use Seg::{Cubic, Line};
    match (a, b) {
        (Line { a: a1, b: a2 }, Line { a: b1, b: b2 }) => {
            if let Some((t, u, p)) = line_line(a1, a2, b1, b2) {
                emit(t, u, p)
            }
            Ok(())
        }
        (Line { a, b }, Cubic { p0, c1, c2, p3 }) => {
            line_curve(a, b, [p0, c1, c2, p3].map(point), &mut emit)
        }
        (Cubic { p0, c1, c2, p3 }, Line { a, b }) => {
            line_curve(a, b, [p0, c1, c2, p3].map(point), &mut |s, t, p| {
                emit(t, s, p)
            })
        }
        (
            Cubic { p0, c1, c2, p3 },
            Cubic {
                p0: q0,
                c1: d1,
                c2: d2,
                p3: q3,
            },
        ) => curve_curve(
            [p0, c1, c2, p3].map(point),
            [q0, d1, d2, q3].map(point),
            &mut emit,
        ),
        _ => Err("Circular arcs are not supported by `meet`"),
    }
}

fn line_line(a1: P, a2: P, b1: P, b2: P) -> Option<(f64, f64, P)> {
    // Even finite f32 segments can overflow their cross product or midpoint.
    let [a1, a2, b1, b2] = [a1, a2, b1, b2].map(point);
    let (r, s) = (sub(a2, a1), sub(b2, b1));
    let den = cross(r, s);
    // Zero means parallel, or the same edge twice, which is not a
    // crossing either. The bound is relative to the two lengths,
    // so a long edge and a short one are judged by the angle
    // between them rather than by the numbers they happen to have.
    if den.abs() <= 1e-9 * (r[0].hypot(r[1]) * s[0].hypot(s[1])).max(1e-9) {
        return None;
    }
    let offset = sub(b1, a1);
    let t = cross(offset, s) / den;
    let u = cross(offset, r) / den;
    if !(-1e-5..=1.0 + 1e-5).contains(&t) || !(-1e-5..=1.0 + 1e-5).contains(&u) {
        return None;
    }
    // Snap a tolerated endpoint overrun to that segment's end;
    // when both roots are interior, average their roundoff.
    let tc = t.clamp(0.0, 1.0);
    let uc = u.clamp(0.0, 1.0);
    let pa = lerp(a1, a2, tc);
    let pb = lerp(b1, b2, uc);
    let [x, y] = if tc != t {
        pa
    } else if uc != u {
        pb
    } else {
        lerp(pa, pb, 0.5)
    };
    Some((tc, uc, P::new(x as f32, y as f32)))
}

/// Copy the segments in order, adding a closing line for a closed path
/// whose endpoints do not already coincide within tolerance.
pub fn segments(path: &super::Path) -> Vec<Seg> {
    let mut segs = path.segs.clone();
    if path.closed
        && let (Some(first), Some(last)) = (segs.first(), segs.last())
    {
        let a = match *last {
            Seg::Line { b, .. } => b,
            Seg::Cubic { p3, .. } => p3,
            Seg::Arc { .. } => super::eval(last, 1.).0,
        };
        let b = match *first {
            Seg::Line { a, .. } => a,
            Seg::Cubic { p0, .. } => p0,
            Seg::Arc { .. } => super::eval(first, 0.).0,
        };
        if super::dist(a, b) > 1e-9 {
            segs.push(Seg::Line { a, b })
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_endpoint_is_isolated_but_a_shared_interval_is_not() {
        let flat = [[0., 0.], [1., 0.], [2., 0.], [3., 0.]];
        let mut hits = vec![];
        line_curve(P::new(-1., 0.), P::new(0., 0.), flat, &mut |s, t, p| {
            hits.push((s, t, p))
        })
        .unwrap();
        assert_eq!(hits, [(1., 0., P::new(0., 0.))]);
        let mut no_hit = |_, _, _| panic!("not isolated");
        assert_eq!(
            line_curve(P::new(1., 0.), P::new(2., 0.), flat, &mut no_hit),
            Err(OVERLAP)
        );
        let mut back = flat;
        back.reverse();
        assert_eq!(curve_curve(flat, back, &mut no_hit), Err(OVERLAP));
    }

    #[test]
    fn line_crossings_snap_only_within_the_endpoint_tolerance() {
        let o = P::new(0., 0.);
        let p = P::new(1., 0.);
        let cut = |x| line_line(o, p, P::new(x, -1.), P::new(x, 1.));
        assert_eq!(cut(1.000001), Some((1., 0.5, p)));
        assert_eq!(
            line_line(P::new(1.000001, -1.), P::new(1.000001, 1.), o, p),
            Some((0.5, 1., p))
        );
        assert!(cut(1.001).is_none());
        assert!(line_line(o, p, o, p).is_none());
        let diagonal = Seg::Line {
            a: o,
            b: P::new(2., 2.),
        };
        let path = super::super::Path {
            segs: vec![diagonal],
            closed: true,
        };
        assert_eq!(
            segments(&path),
            [
                diagonal,
                Seg::Line {
                    a: P::new(2., 2.),
                    b: o
                }
            ]
        );
    }

    #[test]
    fn parameters_follow_the_input_order() {
        let arch = Seg::Cubic {
            p0: P::new(0., 0.),
            c1: P::new(40., 80.),
            c2: P::new(80., 80.),
            p3: P::new(120., 0.),
        };
        let vertical = Seg::Line {
            a: P::new(30., 0.),
            b: P::new(30., 60.),
        };
        let cubic = Seg::Cubic {
            p0: P::new(30., 0.),
            c1: P::new(30., 20.),
            c2: P::new(30., 40.),
            p3: P::new(30., 60.),
        };
        for other in [vertical, cubic] {
            for (a, b, t, u) in [(arch, other, 0.25, 0.75), (other, arch, 0.75, 0.25)] {
                let mut found = false;
                crossings(a, b, |s, r, p| {
                    assert!((s - t).abs() < 1e-7 && (r - u).abs() < 1e-7, "{s} {r}");
                    assert_eq!(p, P::new(30., 45.));
                    found = true;
                })
                .unwrap();
                assert!(found);
            }
        }
    }

    #[test]
    fn circle_intersections_snap_both_ends_but_never_extend_an_empty_line() {
        let o = P::new(0., 0.);
        let a = P::new(-2., 0.);
        let b = P::new(2., 0.);
        let mut hits = vec![];
        assert_eq!(circle_line(o, 2., a, b, |p| hits.push(p)), 0.);
        assert_eq!(hits, [a, b]);
        assert_eq!(circle_line(o, 2., a, a, |_| panic!()), 2.);
        hits.clear();
        let dist = circle_line(o, 2., P::new(-1., 2.), P::new(1., 2.), |p| hits.push(p));
        assert_eq!(dist, 2.);
        assert_eq!(hits, [P::new(0., 2.)]);
    }

    #[test]
    fn closing_a_curved_path_preserves_its_endpoints_and_does_not_enable_arc_crossings()
    {
        let arc = Seg::Arc {
            center: P::new(0., 0.),
            r: 2.,
            from: 0.,
            sweep: 90.,
        };
        let cubic = Seg::Cubic {
            p0: P::new(0., 2.),
            c1: P::new(0., 3.),
            c2: P::new(3., 4.),
            p3: P::new(4., 4.),
        };
        for segment in [cubic, arc] {
            let closed = segments(&super::super::Path {
                segs: vec![segment],
                closed: true,
            });
            assert_eq!(closed.len(), 2);
            let Seg::Line { a, b } = closed[1] else {
                panic!()
            };
            assert_eq!(a, super::super::eval(&segment, 1.).0);
            assert_eq!(b, super::super::eval(&segment, 0.).0);
        }
        assert!(
            crossings(arc, cubic, |_, _, _| panic!())
                .unwrap_err()
                .contains("arc")
        );
        let diagonal = Seg::Line {
            a: P::new(-1., -1.),
            b: P::new(1., 1.),
        };
        let cross = Seg::Line {
            a: P::new(-1., 1.),
            b: P::new(1., -1.),
        };
        let mut hits = vec![];
        crossings(diagonal, cross, |t, u, p| hits.push((t, u, p))).unwrap();
        assert_eq!(hits, [(0.5, 0.5, P::new(0., 0.))]);
    }

    #[test]
    fn root_isolation_keeps_endpoints_and_even_multiplicity_contacts_once() {
        let roots = isolated_roots(&[0., 0.25, 0.25, 0.5, 0.75, 1.], 1e-14, |t| {
            t * (1. - t) * (t - 0.5).powi(2)
        });
        assert_eq!(roots, [0., 0.5, 1.]);
        // Bernstein coefficients of (2t - 1)^2.
        assert_eq!(stationary_roots(&[1., -1., 1.]), [0.5]);
        assert!(stationary_roots(&[-1., -3., -5.]).is_empty());
    }

    #[test]
    fn a_retracing_cubic_can_cross_the_same_circle_six_times() {
        // Twice the third Chebyshev polynomial on [-1,1] traverses the
        // diameter three times. Each distinct parameter is a separate visit.
        let controls = [-2., 10., -10., 2.].map(|x| P::new(x, 0.));
        let mut hits = vec![];
        let d = circle_cubic(P::new(0., 0.), 1., controls, |p| hits.push(p));
        assert!(d < 1e-6);
        assert_eq!(hits, [-1., 1., 1., -1., -1., 1.].map(|x| P::new(x, 0.)));
        let mut touches = vec![];
        circle_cubic(P::new(0., 0.), 2., controls, |p| touches.push(p));
        assert_eq!(touches, [-2., 2., -2., 2.].map(|x| P::new(x, 0.)));
    }

    #[test]
    fn a_missed_circle_reports_the_nearest_distance_at_a_stationary_point_or_endpoint() {
        let o = P::new(0., 0.);
        let miss = |_| panic!("the circle is out of reach");
        let arch = [
            P::new(-3., 6.),
            P::new(-1., 2.),
            P::new(1., 2.),
            P::new(3., 6.),
        ];
        assert_eq!(circle_cubic(o, 2., arch, miss), 3.);
        assert_eq!(circle_line(o, 2., P::new(9., 4.), P::new(3., 4.), miss), 5.);
        assert_eq!(circle_line(o, 2., P::new(3., 4.), P::new(9., 4.), miss), 5.);
    }

    #[test]
    fn line_crossings_stay_finite_when_the_two_estimates_overflow_their_sum() {
        let dx = 2f32.powi(120);
        for x in [2f32.powi(127), -2f32.powi(127)] {
            let (a, b) = (P::new(x - dx, 0.), P::new(x + dx, 0.));
            let (c, d) = (P::new(x, -1.), P::new(x, 1.));
            assert_eq!(line_line(a, b, c, d), Some((0.5, 0.5, P::new(x, 0.))));
        }
    }

    #[test]
    fn a_cubic_tangent_returns_one_root_even_between_binary_subdivisions() {
        let start = P::new(0., 0.);
        let end = P::new(3., 0.);
        // y(t) = 3 (a (1 - t) - b t)^2 touches the axis at a / (a + b).
        for (a, b) in [
            (1., 1.),
            (1., 2.),
            (2., 1.),
            (1., 5.),
            (2., 3.),
            (1024., 5120.),
        ] {
            let curve = [
                [0., 3. * a * a],
                [1., a * a - 2. * a * b],
                [2., b * b - 2. * a * b],
                [3., 3. * b * b],
            ];
            let mut hits = vec![];
            line_curve(start, end, curve, &mut |s, t, p| hits.push((s, t, p))).unwrap();
            let root = a / (a + b);
            assert_eq!(hits.len(), 1, "{root} {hits:?}");
            let (s, t, p) = hits[0];
            assert!((s - root).abs() < 1e-12 && (t - root).abs() < 1e-12);
            assert!(f64::from(p.y).abs() <= 1e-12 * a * b);
        }
    }

    #[test]
    fn a_tangent_does_not_mask_a_separate_crossing_or_snap_a_nearby_endpoint() {
        let roots = |heights: [f64; 4]| {
            let mut hits = vec![];
            let curve = [0, 1, 2, 3].map(|i| [i as f64, heights[i]]);
            line_curve(P::new(0., 0.), P::new(3., 0.), curve, &mut |_, t, _| {
                hits.push(t)
            })
            .unwrap();
            hits
        };
        // (3t - 1)^2 (3t - 2) touches the axis, then crosses it.
        let hits = roots([-2., 3., -4., 4.]);
        assert_eq!(hits.len(), 2);
        assert!((hits[0] - 1. / 3.).abs() < 1e-12);
        assert!((hits[1] - 2. / 3.).abs() < 1e-12);
        // y(t) = 1 - (2^60 + 1)t^3 starts one unit above the axis.
        let hits = roots([1., 1., 1., -2f64.powi(60)]);
        assert_eq!(hits.len(), 1);
        assert!((hits[0] - 2f64.powi(-20)).abs() < 1e-14);
    }
}
