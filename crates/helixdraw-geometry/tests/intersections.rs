//! Intersections and closest approaches reported to geometry clients.
use helixdraw_geometry::{
    P,
    geom::{Seg, meet},
};

#[test]
fn a_tangent_reports_one_contact_for_a_line_or_the_same_cubic() {
    let center = P::new(2., 5.);
    let controls = [-4., 0., 4., 8.].map(|x| P::new(x, 8.));
    let mut hits = vec![];
    let distance = meet::circle_cubic(center, 3., controls, |p| hits.push(p));
    assert_eq!(distance, 3.);
    assert_eq!(hits, [P::new(2., 8.)]);
    for (a, b) in [(controls[0], controls[3]), (controls[3], P::new(2., 8.))] {
        let mut line_hits = vec![];
        assert_eq!(
            meet::circle_line(center, 3., a, b, |p| line_hits.push(p)),
            distance
        );
        assert_eq!(line_hits, hits);
    }
}

#[test]
fn crossing_parameters_track_both_travel_directions_after_subdivision() {
    let arch = Seg::Cubic {
        p0: P::new(0., 0.),
        c1: P::new(4., 4.),
        c2: P::new(8., 4.),
        p3: P::new(12., 0.),
    };
    let (a, b) = (P::new(12., 2.25), P::new(-12., 2.25));
    // y = 12t(1-t) reaches 2.25 at t = 1/4 and 3/4.
    for cut in [
        Seg::Line { a, b },
        Seg::Cubic {
            p0: a,
            c1: P::new(4., a.y),
            c2: P::new(-4., a.y),
            p3: b,
        },
    ] {
        for (first, second, swap) in [(arch, cut, false), (cut, arch, true)] {
            let mut seen = [false; 2];
            meet::crossings(first, second, |t, u, point| {
                let (along, across) = if swap { (u, t) } else { (t, u) };
                let i = usize::from(point.x > 6.);
                let x = [3., 9.][i];
                assert!((along - x / 12.).abs() < 1e-6);
                assert!((across - (12. - x) / 24.).abs() < 1e-6);
                assert_eq!(point, P::new(x as f32, 2.25));
                seen[i] = true;
            })
            .unwrap();
            assert_eq!(seen, [true, true]);
        }
    }
}

#[test]
fn closing_a_triangle_adds_only_the_missing_edge_to_the_intersection_set() {
    use helixdraw_geometry::{geom::resolve, ir::Item};
    let a = P::new(1., 2.);
    let (b, c) = (P::new(7., 2.), P::new(7., 8.));
    let cutter = Seg::Line {
        a: P::new(1., 5.),
        b: P::new(9., 5.),
    };
    for pts in [vec![a, b, c], vec![a, b, c, a]] {
        let path = resolve(&Item::Line {
            pts,
            closed: true,
            style: Default::default(),
        })
        .unwrap();
        let sides = meet::segments(&path);
        assert_eq!(sides.len(), 3);
        let mut hits = Vec::new();
        for edge in sides {
            meet::crossings(edge, cutter, |t, u, p| hits.push((t, u, p))).unwrap();
        }
        assert_eq!(
            hits,
            [(0.5, 0.75, P::new(7., 5.)), (0.5, 0.375, P::new(4., 5.))]
        );
    }
}

#[test]
fn a_shared_curve_span_is_distinguished_from_a_shared_endpoint() {
    let point = |x| P::new(x, 1.);
    let cubic = Seg::Cubic {
        p0: point(0.),
        c1: point(1.),
        c2: point(2.),
        p3: point(3.),
    };
    let line = |a, b| Seg::Line {
        a: point(a),
        b: point(b),
    };
    let mut hits = Vec::new();
    meet::crossings(cubic, line(5., 3.), |t, u, p| hits.push((t, u, p))).unwrap();
    assert_eq!(hits, [(1., 1., point(3.))]);
    for other in [cubic, line(1., 2.)] {
        let error = meet::crossings(cubic, other, |_, _, _| panic!()).unwrap_err();
        assert!(error.contains("overlap"));
    }
    for other in [
        line(0., 0.),
        line(4., 6.),
        Seg::Line {
            a: P::new(6., 2.),
            b: P::new(2., 2.),
        },
    ] {
        meet::crossings(other, cubic, |_, _, _| panic!()).unwrap();
    }
}

#[test]
fn a_line_intersection_keeps_its_parameters_when_the_drawing_is_enlarged() {
    for span in [16., 2f32.powi(72), 2f32.powi(126)] {
        let horizontal = Seg::Line {
            a: P::new(-span, 0.),
            b: P::new(span, 0.),
        };
        let vertical = Seg::Line {
            a: P::new(span * 0.5, -span),
            b: P::new(span * 0.5, span),
        };
        let mut hits = vec![];
        meet::crossings(horizontal, vertical, |t, u, p| hits.push((t, u, p))).unwrap();
        assert_eq!(hits, [(0.75, 0.5, P::new(span * 0.5, 0.))], "{span}");
    }
}

#[test]
fn a_tangent_is_one_contact_between_a_miss_and_two_crossings() {
    // y = 3(1-6t)^2, x = 3t. The minimum lies between the two endpoints.
    let parabola = Seg::Cubic {
        p0: P::new(0., 3.),
        c1: P::new(1., -9.),
        c2: P::new(2., 15.),
        p3: P::new(3., 75.),
    };
    for (y, n) in [(-0.000003, 0), (0., 1), (0.000003, 2)] {
        let axis = Seg::Line {
            a: P::new(0., y),
            b: P::new(3., y),
        };
        for (a, b) in [(axis, parabola), (parabola, axis)] {
            let mut hits = vec![];
            meet::crossings(a, b, |t, u, p| {
                assert!((t - u).abs() < 1e-9);
                assert!((p.y - y).abs() < 1e-8);
                hits.push(p.x)
            })
            .unwrap();
            assert_eq!(hits.len(), n, "{hits:?}");
            hits.sort_by(f32::total_cmp);
            if n == 1 {
                assert_eq!(hits, [0.5]);
            }
            if n == 2 {
                assert!(hits[0] < 0.5 && hits[1] > 0.5);
            }
        }
    }
}

#[test]
fn stretching_a_cubic_across_a_vertical_tangent_keeps_one_contact() {
    let axis = Seg::Line {
        a: P::new(0., 3.),
        b: P::new(0., 0.),
    };
    // x = 3s(1-6t)^2, y = 3t. The line runs in the opposite direction.
    for s in [1., 2f32.powi(20), -2f32.powi(20)] {
        let curve = Seg::Cubic {
            p0: P::new(3. * s, 0.),
            c1: P::new(-9. * s, 1.),
            c2: P::new(15. * s, 2.),
            p3: P::new(75. * s, 3.),
        };
        let mut hits = vec![];
        meet::crossings(curve, axis, |t, u, p| hits.push((t, u, p))).unwrap();
        let [(t, u, p)] = hits[..] else {
            panic!("expected one contact at scale {s}, got {hits:?}");
        };
        assert!((t - 1. / 6.).abs() < 1e-12 && (u - 5. / 6.).abs() < 1e-12);
        assert!(p.x.abs() <= 1e-12 * s.abs());
        assert_eq!(p.y, 0.5);
    }
}
