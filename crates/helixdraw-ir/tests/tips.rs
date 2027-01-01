//! Public sizing rules for endpoint decorations on a scaled stroke.
use helixdraw_ir::{Arrow, Heads, Style, Tip, TipFill, TipKind, TipMode, Tips};

#[test]
fn scaling_the_pen_and_its_stack_scales_all_longitudinal_distances() {
    use TipKind::*;
    for kind in [
        To,
        Stealth,
        Latex,
        Triangle,
        Kite,
        Bar,
        Circle,
        Bracket,
        Hook,
        Implies,
        ClassicalRight,
        CmRight,
        ButtCap,
        RoundCap,
        TriangleCap,
        FastRound,
        FastTriangle,
    ] {
        for fill in [TipFill::Ink, TipFill::Open] {
            let distances = |scale: f32| {
                let pen = 2. * scale;
                let tip = Tip {
                    kind,
                    fill,
                    length: 10. * scale,
                    width: 6. * scale,
                    inset: 2. * scale,
                    tipend: 1.5 * scale,
                    arc: 45.,
                    ..Tip::head(pen)
                };
                [tip.visual(), tip.lead(pen), tip.shorten(pen), tip.pen(pen)]
            };
            let reference = distances(1.);
            for scale in [0.25, 3.] {
                for (got, want) in distances(scale).into_iter().zip(reference) {
                    assert!(
                        got >= 0. && (got - want * scale).abs() < 1e-4,
                        "{kind:?} {fill:?} {got} {want}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_double_stroke_sizes_implicit_tips_without_replacing_explicit_ones() {
    let mut style = Style {
        width: 2.,
        core: Some(1.),
        double: Some(helixdraw_ir::Rgba::rgb(1., 1., 1.)),
        arrow: Arrow::Both,
        tips: Tips::Proper,
        heads: Heads {
            quick_end: true,
            ..Heads::default()
        },
        ..Style::default()
    };
    let width = style.outer_width();
    assert!(style.heads.is_none());
    assert!(!style.heads_drawn(0.) && style.heads_drawn(1.));
    let hook = Tip {
        kind: TipKind::Hook,
        mode: TipMode::Flex(1.),
        arc: 30.,
        ..Tip::head(2.)
    };
    style.heads.start[0] = hook;
    style.heads.start[1] = Tip {
        sep: 3.,
        ..Tip::SPACE
    };
    style.heads.nstart = 2;
    let (start, n) = style.heads.list(Arrow::Start, width);
    assert_eq!(&start[..n], style.heads.at(Arrow::Start));
    assert_eq!(n, 2);
    assert!(start[0].mode.on_the_curve() && start[0].is_open());
    assert!(!style.heads.cuts_quickly(Arrow::Start));
    assert!((start[0].hook_reach() - 5.).abs() < 1e-5);
    assert_eq!(start[1].shorten(width), 0.);
    let (end, m) = style.heads.list(Arrow::End, width);
    assert_eq!(m, 1);
    assert_eq!(end[0], Tip::head(5.));
    assert!(!end[0].is_cap() && style.heads.cuts_quickly(Arrow::End));
    assert_eq!(style.heads.list(Arrow::No, width).1, 0);
    style.tips = Tips::Always;
    assert!(style.heads_drawn(0.));
    style.tips = Tips::Never;
    assert!(!style.heads_drawn(100.));
}

#[test]
fn implicit_triangle_stops_the_shaft_where_it_reaches_one_pen_width() {
    let tip = Tip::head(1.);
    assert_eq!(tip.kind, TipKind::Triangle);
    assert_eq!(tip.length, 8.);
    assert!((tip.width - 6.72).abs() < 1e-4);
    assert!(tip.width_of > 0. && !tip.is_open());
    let apex = 2. * (0.5 * tip.width / tip.length).atan().to_degrees();
    assert!((apex - 45.56).abs() < 0.05);
    assert!((tip.shorten(1.) - 8. / 6.72).abs() < 1e-4);
}
