//! Resolved arrowheads are shared by measurement and each writer.
use helixdraw_geometry::{Font, bounds_of, geom, palette, tips};
use helixdraw_ir::{
    Arrow, Cap, Item, Join, P, Paint, Rgba, Style, Tile, Tip, TipFill, TipMode, Tips,
};

fn line(a: P, b: P, style: Style) -> Item {
    Item::Line {
        pts: vec![a, b],
        closed: false,
        style,
    }
}

#[test]
fn paint_is_resolved_in_drawing_order_with_spaces_left_in_the_stack() {
    let red = Rgba::with_alpha(1., 0., 0., 0.7);
    let blue = Rgba::rgb(0., 0., 1.);
    let mut style = Style {
        arrow: Arrow::Both,
        width: 2.,
        miterlimit: 7.,
        ..Style::default()
    };
    let tip = Tip::head(style.width);
    style.heads.start[0] = Tip {
        fill: TipFill::Open,
        cap_round: true,
        ..tip
    };
    style.heads.nstart = 1;
    style.heads.end[0] = Tip {
        ink: Some(red),
        line: 1.5,
        fill: TipFill::Path,
        join_round: true,
        ..tip
    };
    style.heads.end[1] = Tip {
        sep: 4.,
        ..Tip::SPACE
    };
    style.heads.end[2] = Tip {
        fill: TipFill::Colour(blue),
        ..tip
    };
    style.heads.nend = 3;
    let path =
        geom::resolve(&line(P::new(0., 0.), P::new(100., 0.), style.clone())).unwrap();
    for paint in [
        Paint::Solid(blue),
        Paint::Fade(blue),
        Paint::Pattern {
            tile: Tile::Dots,
            color: blue,
        },
    ] {
        style.fill = Some(paint);
        let heads: Vec<_> = tips::arrowheads(&path, &style).collect();
        assert_eq!(heads.len(), 3);
        assert_eq!(heads[0].fill, Some(blue));
        let pen = heads[0].stroke.unwrap();
        assert_eq!(pen.color, red);
        assert_eq!(pen.width, 1.5);
        assert_eq!(pen.join, Join::Round);
        assert_eq!(heads[1].fill, Some(blue));
        assert!(heads[1].stroke.is_none());
        assert_eq!(heads[2].fill, None);
        let pen = heads[2].stroke.unwrap();
        assert_eq!(pen.color, palette::text());
        assert_eq!(pen.width, 2.);
        assert_eq!(pen.cap, Cap::Round);
        assert_eq!(pen.miterlimit, 7.);
        let (tips::Placed::Move(a), tips::Placed::Move(b)) =
            (heads[0].commands[0], heads[1].commands[0])
        else {
            panic!("missing contour")
        };
        assert!((a.x - b.x - (tip.length + 4.)).abs() < 1e-4);
    }
    style.fill = None;
    assert_eq!(
        tips::arrowheads(&path, &style).next().unwrap().fill,
        Some(red)
    );
}

#[test]
fn a_spot_points_up_without_replacing_any_cut_and_respects_visibility() {
    let mut style = Style {
        arrow: Arrow::End,
        ..Style::default()
    };
    let p = P::new(3., 4.);
    let item = line(p, p, style.clone());
    let mut path = geom::resolve(&item).unwrap();
    let tip = tips::arrowheads(&path, &style).next().unwrap();
    assert!(tip.commands.iter().any(
        |cmd| matches!(cmd, tips::Placed::Move(q) | tips::Placed::Line(q) if *q == p)
    ));
    let b = bounds_of(&[item], Font::builtin()).unwrap();
    assert_eq!(b.max.y, p.y);
    assert_eq!(b.min.y, p.y - Tip::head(style.width).length);
    style.tips = Tips::Proper;
    assert_eq!(tips::arrowheads(&path, &style).count(), 0);
    path.segs.push(geom::Seg::Line {
        a: p,
        b: p.shifted(20., 0.),
    });
    assert_eq!(tips::arrowheads(&path, &style).count(), 1);
    path.closed = true;
    assert_eq!(tips::arrowheads(&path, &style).count(), 0);
    path.closed = false;
    style.tips = Tips::Never;
    assert_eq!(tips::arrowheads(&path, &style).count(), 0);
    style.tips = Tips::Always;
    style.arrow = Arrow::No;
    assert_eq!(tips::arrowheads(&path, &style).count(), 0);
}

#[test]
fn two_curved_stacks_match_separate_endpoint_lookups() {
    let path = geom::Path {
        segs: vec![
            geom::Seg::Cubic {
                p0: P::new(0., 0.),
                c1: P::new(20., 60.),
                c2: P::new(40., 20.),
                p3: P::new(60., 30.),
            },
            geom::Seg::Arc {
                center: P::new(60., 0.),
                r: 30.,
                from: 90.,
                sweep: -130.,
            },
        ],
        closed: false,
    };
    let mut style = Style {
        arrow: Arrow::Both,
        stroke: Some(Rgba::rgb(0., 1., 0.)),
        ..Style::default()
    };
    let tip = Tip {
        mode: TipMode::Bend,
        ..Tip::head(1.)
    };
    style.heads.start[..2].fill(tip);
    style.heads.end[..2].fill(tip);
    style.heads.nstart = 2;
    style.heads.nend = 2;
    let ends = geom::arrow_ends(&path).unwrap();
    let (a, b) = tips::shortening(&style.heads, style.arrow, style.width);
    let mut iter = tips::arrowheads(&path, &style);
    for (end, which, cut) in [(ends.end, Arrow::End, b), (ends.start, Arrow::Start, a)] {
        for (tip, seat) in tips::seats(&path, end, which, cut, &style) {
            let head = iter.next().unwrap();
            assert_eq!(head.fill, style.stroke);
            assert_eq!(head.commands, tips::placed(&tip, seat, &style));
        }
    }
    assert!(iter.next().is_none());
}

fn spec(kind: helixdraw_ir::TipKind) -> tips::TipSpec {
    tips::TipSpec {
        kind,
        length: None,
        width: None,
        inset: None,
        angle: None,
        side: None,
        line: None,
        sep: None,
        fill: TipFill::Ink,
        ink: None,
        scale: (1., 1.),
        slant: 0.,
        arc: None,
        reversed: false,
        harpoon: false,
        swap: false,
        cap: None,
        join: None,
        mode: None,
    }
}

#[test]
fn resolving_each_default_tip_preserves_its_contour_and_paint() {
    use helixdraw_ir::TipKind::*;
    use tips::Placed;
    let font = Font::builtin();
    for (kind, commands) in [
        (To, "MCC"),
        (Stealth, "MLLLZ"),
        (Latex, "MCCZ"),
        (Triangle, "MLLZ"),
        (Kite, "MLLLZ"),
        (Bar, "ML"),
        (Circle, "MCCCCZ"),
        (Bracket, "MLMLML"),
        (Hook, "MCCCC"),
        (Space, ""),
        (Implies, "MCC"),
        (ClassicalRight, "MCC"),
        (CmRight, "MCC"),
        (ButtCap, "MLLLZ"),
        (RoundCap, "MLCCLZ"),
        (TriangleCap, "MLLLLZ"),
        (FastRound, "MLCCLCCZ"),
        (FastTriangle, "MLLLLLZ"),
    ] {
        let mut stack = tips::ArrowSpec::default();
        tips::push(&mut stack, Arrow::End, spec(kind), None).unwrap();
        let mut style = Style {
            stroke: Some(palette::text()),
            width: 2.,
            ..Default::default()
        };
        (style.arrow, style.heads) = tips::resolve(&stack, &style).unwrap();
        assert_eq!(style.arrow, Arrow::End);
        let item = line(P::new(-41., 7.), P::new(42., 7.), style.clone());
        let path = geom::resolve(&item).unwrap();
        let heads = tips::arrowheads(&path, &style).collect::<Vec<_>>();
        let bounds =
            helixdraw_geometry::bounds::bounds_with_arrowheads(&item, font, &heads)
                .unwrap();
        assert_eq!(bounds_of(&[item], font), Some(bounds));
        assert!(
            bounds.is_finite() && bounds.min.x <= -41. && bounds.max.x >= 42.,
            "{kind:?} {bounds:?}"
        );
        if kind == Space {
            assert!(heads.is_empty());
            continue;
        }
        let [head] = heads.as_slice() else {
            panic!("expected one {kind:?}")
        };
        let shape: String = head
            .commands
            .iter()
            .map(|c| match c {
                Placed::Move(_) => 'M',
                Placed::Line(_) => 'L',
                Placed::Curve(..) => 'C',
                Placed::Close => 'Z',
            })
            .collect();
        assert_eq!(shape, commands, "{kind:?}");
        assert_eq!(head.fill.is_some(), commands.ends_with('Z'), "{kind:?}");
        assert_eq!(head.stroke.is_some(), !commands.ends_with('Z'), "{kind:?}");
    }
}

#[test]
fn stacked_tips_use_the_final_double_stroke_and_independent_stops() {
    use helixdraw_ir::TipKind;
    use tips::{ArrowSpec, Size, Stop};
    let mut stack = ArrowSpec::default();
    let mut tip = spec(TipKind::Triangle);
    tip.length = Some(Size::Stroke {
        dim: 4.,
        lwf: 1.,
        outer: 0.,
    });
    tip.width = Some(Size::Length {
        dim: 1.,
        lf: 0.5,
        lwf: 0.,
    });
    tip.sep = Some(Size::Length {
        dim: 2.,
        lf: 0.,
        lwf: 0.,
    });
    tip.mode = Some(TipMode::Quick);
    tips::push(&mut stack, Arrow::Both, tip, None).unwrap();
    tip.mode = Some(TipMode::Bend);
    tips::push(&mut stack, Arrow::End, tip, Some(Stop::Base)).unwrap();
    let before = stack.clone();
    assert!(tips::push(&mut stack, Arrow::Both, tip, None).is_err());
    assert_eq!(stack, before);

    for (core, length) in [(2., 10.), (6., 14.)] {
        let style = Style {
            width: 2.,
            core: Some(core),
            double: Some(palette::text()),
            ..Default::default()
        };
        let (arrow, heads) = tips::resolve(&stack, &style).unwrap();
        assert_eq!(arrow, Arrow::Both);
        assert!(heads.cuts_quickly(Arrow::Start));
        assert!(!heads.cuts_quickly(Arrow::End));
        let [outer, inner] = heads.at(Arrow::End) else {
            panic!()
        };
        assert_eq!(outer.mode, TipMode::Flex(1.));
        assert_eq!(inner.mode, TipMode::Bend);
        assert_eq!((outer.length, outer.width), (length, 1. + 0.5 * length));
        let (start, end) = tips::shortening(&heads, arrow, style.width);
        assert!(0. < start && start < length);
        assert_eq!(end, 2. * (length + 2.));
    }
}
