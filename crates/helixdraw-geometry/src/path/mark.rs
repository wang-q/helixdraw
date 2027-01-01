//! Marks placed along a path: a small shape anchored at a point of the path.
//!
//! Each evaluated `mark` is placed along the path by arc length
//! and emitted as ordinary IR items, so neither SVG nor PDF needs a new branch.

use crate::geom::{self, Path};
use crate::ir::{Item, P, Paint, Rgba, Style};
use crate::palette;
use crate::tips::Cmd;
use helixdraw_ir::MarkerOutline as Prepared;

/// Which point of the mark sits on the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// The point in the direction of travel.
    Tip,
    /// The back of the shape.
    Base,
    /// The middle of the shape.
    Center,
}

/// How a mark shortens the path it sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shorten {
    /// Cut the path back from its start.
    Start,
    /// Cut the path back from its end.
    End,
}

/// Where along the path a mark sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Position {
    /// A fraction of the path's length, in `0..=1`.
    Fraction(f32),
    /// An absolute distance from the start, in logical pixels.
    Length(f32),
}

/// The outline a mark name selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    /// Round mark, elliptical for unequal dimensions.
    Circle,
    /// Box with sides parallel to the local axes.
    Square,
    /// Diamond with two vertices on the tangent.
    Diamond,
    /// Open segment perpendicular to the tangent.
    Bar,
    /// Triangular head with a straight back.
    Triangle,
    /// Arrowhead with a notched back.
    Stealth,
    /// Four-sided head with adjustable shoulder positions.
    Kite,
    /// Closed head with two curved flanks.
    Latex,
    /// Open tip formed by two curves.
    To,
}

/// A validated `mark` value, before the receiving path supplies its geometry and ink.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// Location of the anchor by arc length.
    pub position: Position,
    /// Local outline selected by [`parse_kind`].
    pub kind: ShapeKind,
    /// Point on the outline to place at `position`.
    pub anchor: Anchor,
    /// Point the local horizontal axis against the direction of travel.
    pub reversed: bool,
    /// Reflect the mark across its local horizontal axis.
    pub flip: bool,
    /// Horizontal shear per unit of local height.
    pub slant: f32,
    /// Extent along the tangent before scaling, in logical pixels.
    pub length: Option<f32>,
    /// Extent across the tangent before scaling, in logical pixels.
    pub width: Option<f32>,
    /// Common multiplier for both dimensions and the inset.
    pub scale: f32,
    /// Distance from the back to the notch or shoulders before scaling.
    pub inset: Option<f32>,
    /// Stroke width in logical pixels. Inherits the path's width when omitted.
    pub line_width: Option<f32>,
    /// Omitted for the shape default, `Some(None)` to disable filling.
    pub fill: Option<Option<Rgba>>,
    /// Omitted for the shape default, `Some(None)` to disable stroking.
    pub stroke: Option<Option<Rgba>>,
    /// Optional path end to trim when placing this mark.
    pub shorten: Option<Shorten>,
}

/// The marks placed on one path and how much of the path they cut away.
#[derive(Clone, Debug)]
pub struct Placed {
    /// Items drawn on top of the path, in written order.
    pub items: Vec<Item>,
    /// Distance to remove from the path's start.
    pub trim_start: f32,
    /// Distance to remove from the path's end.
    pub trim_end: f32,
}

/// Build a centered, unscaled mark. Unknown names return an error.
pub fn shape(name: &str, position: Position) -> Result<Spec, String> {
    let kind = parse_kind(name)?;
    Ok(Spec {
        position,
        kind,
        anchor: Anchor::Center,
        reversed: false,
        flip: false,
        slant: 0.0,
        length: None,
        width: None,
        scale: 1.0,
        inset: None,
        line_width: None,
        fill: None,
        stroke: None,
        shorten: None,
    })
}

/// Parse a mark name ignoring surrounding spaces and ASCII case. Aliases
/// include `box` for `square`, `|` for `bar` and `>` for `to`.
pub fn parse_kind(name: &str) -> Result<ShapeKind, String> {
    let name = name.trim();
    let lower = name.to_ascii_lowercase();
    Ok(match lower.as_str() {
        "circle" => ShapeKind::Circle,
        "square" | "box" => ShapeKind::Square,
        "diamond" => ShapeKind::Diamond,
        "bar" | "|" => ShapeKind::Bar,
        "triangle" => ShapeKind::Triangle,
        "stealth" => ShapeKind::Stealth,
        "kite" => ShapeKind::Kite,
        "latex" => ShapeKind::Latex,
        "to" | ">" => ShapeKind::To,
        _ => {
            return Err(format!(
                "Unknown mark shape `{name}`: expected circle, square, diamond, bar, triangle, stealth, kite, latex, or to"
            ));
        }
    })
}

fn shape_size(spec: &Spec) -> (f32, f32, f32) {
    let (base_len, base_wid, ratio, base_inset) = match spec.kind {
        ShapeKind::Circle => (8.0, 8.0, 1.0, 0.0),
        ShapeKind::Square => (8.0, 8.0, 1.0, 0.0),
        ShapeKind::Diamond => (10.0, 8.0, 0.8, 0.0),
        ShapeKind::Bar => (0.0, 10.0, 0.0, 0.0),
        ShapeKind::Triangle => (10.0, 7.5, 0.75, 0.0),
        ShapeKind::Stealth => (10.0, 7.5, 0.75, 3.25),
        ShapeKind::Kite => (10.0, 5.0, 0.5, 2.5),
        ShapeKind::Latex => (10.0, 7.5, 0.75, 0.0),
        ShapeKind::To => (10.0, 8.0, 0.8, 0.0),
    };
    let length = spec.length.unwrap_or(base_len);
    let width = spec.width.unwrap_or(match spec.kind {
        ShapeKind::Bar => base_wid,
        _ => {
            if spec.length.is_some() {
                length * ratio
            } else {
                base_wid
            }
        }
    });
    let inset = spec.inset.unwrap_or(match spec.kind {
        ShapeKind::Stealth => 0.325 * length,
        ShapeKind::Kite => 0.25 * length,
        _ => base_inset,
    });
    (
        length * spec.scale,
        width * spec.scale,
        inset.clamp(0.0, length).max(0.0) * spec.scale,
    )
}

fn outline(kind: ShapeKind, length: f32, width: f32, inset: f32) -> Vec<Cmd> {
    let lx = length * 0.5;
    let ly = width * 0.5;
    let mut cmds = Vec::new();
    match kind {
        ShapeKind::Circle => {
            let k = geom::KAPPA;
            cmds.push(Cmd::Move(P::new(lx, 0.0)));
            cmds.push(Cmd::Curve(
                P::new(lx, k * ly),
                P::new(k * lx, ly),
                P::new(0.0, ly),
            ));
            cmds.push(Cmd::Curve(
                P::new(-k * lx, ly),
                P::new(-lx, k * ly),
                P::new(-lx, 0.0),
            ));
            cmds.push(Cmd::Curve(
                P::new(-lx, -k * ly),
                P::new(-k * lx, -ly),
                P::new(0.0, -ly),
            ));
            cmds.push(Cmd::Curve(
                P::new(k * lx, -ly),
                P::new(lx, -k * ly),
                P::new(lx, 0.0),
            ));
            cmds.push(Cmd::Close);
        }
        ShapeKind::Square => {
            cmds.push(Cmd::Move(P::new(-lx, -ly)));
            cmds.push(Cmd::Line(P::new(lx, -ly)));
            cmds.push(Cmd::Line(P::new(lx, ly)));
            cmds.push(Cmd::Line(P::new(-lx, ly)));
            cmds.push(Cmd::Close);
        }
        ShapeKind::Diamond => {
            cmds.push(Cmd::Move(P::new(lx, 0.0)));
            cmds.push(Cmd::Line(P::new(0.0, ly)));
            cmds.push(Cmd::Line(P::new(-lx, 0.0)));
            cmds.push(Cmd::Line(P::new(0.0, -ly)));
            cmds.push(Cmd::Close);
        }
        ShapeKind::Bar => {
            if ly > 0.0 {
                cmds.push(Cmd::Move(P::new(0.0, -ly)));
                cmds.push(Cmd::Line(P::new(0.0, ly)));
            }
        }
        ShapeKind::Triangle => {
            cmds.push(Cmd::Move(P::new(lx, 0.0)));
            cmds.push(Cmd::Line(P::new(-lx, ly)));
            cmds.push(Cmd::Line(P::new(-lx, -ly)));
            cmds.push(Cmd::Close);
        }
        ShapeKind::Stealth => {
            cmds.push(Cmd::Move(P::new(lx, 0.0)));
            cmds.push(Cmd::Line(P::new(-lx, ly)));
            cmds.push(Cmd::Line(P::new(-lx + inset, 0.0)));
            cmds.push(Cmd::Line(P::new(-lx, -ly)));
            cmds.push(Cmd::Close);
        }
        ShapeKind::Kite => {
            cmds.push(Cmd::Move(P::new(lx, 0.0)));
            cmds.push(Cmd::Line(P::new(-lx + inset, ly)));
            cmds.push(Cmd::Line(P::new(-lx, 0.0)));
            cmds.push(Cmd::Line(P::new(-lx + inset, -ly)));
            cmds.push(Cmd::Close);
        }
        ShapeKind::Latex => {
            // The flanks of the `Latex` tip, shifted so the silhouette centres
            // on zero: the tip is `+lx`, the back `-lx`.
            let ox = lx;
            cmds.push(Cmd::Move(P::new(-lx, ly)));
            cmds.push(Cmd::Curve(
                P::new(-0.55 * length + ox, 0.62 * ly),
                P::new(-0.3 * length + ox, 0.2 * ly),
                P::new(ox, 0.0),
            ));
            cmds.push(Cmd::Curve(
                P::new(-0.3 * length + ox, -0.2 * ly),
                P::new(-0.55 * length + ox, -0.62 * ly),
                P::new(-lx, -ly),
            ));
            cmds.push(Cmd::Close);
        }
        ShapeKind::To => {
            const BACK: f32 = 0.933_333_3;
            const KNEE: f32 = 0.2;
            let ox = lx;
            cmds.push(Cmd::Move(P::new(-lx, ly)));
            cmds.push(Cmd::Curve(
                P::new(-BACK * length + ox, 0.625 * ly),
                P::new(-KNEE * length + ox, 0.0625 * ly),
                P::new(ox, 0.0),
            ));
            cmds.push(Cmd::Curve(
                P::new(-KNEE * length + ox, -0.0625 * ly),
                P::new(-BACK * length + ox, -0.625 * ly),
                P::new(-lx, -ly),
            ));
        }
    }
    cmds
}

fn is_solid(kind: ShapeKind) -> bool {
    !matches!(kind, ShapeKind::Bar | ShapeKind::To)
}

/// Returns the outline, half length and anchor offset for path trimming.
pub fn at_point(
    spec: &Spec,
    style: &Style,
    hit: geom::Hit,
    opacity: f32,
) -> (Item, f32, f32) {
    let prepared = prepare(spec, style, hit.tangent, opacity);
    (prepared.at(hit.p), prepared.lx, prepared.ax)
}

pub(crate) fn prepare(
    spec: &Spec,
    style: &Style,
    tangent: (f32, f32),
    opacity: f32,
) -> Prepared {
    // Only inherited stroke ink already includes the path's opacity.
    let fade = |c: Rgba| Rgba {
        a: c.a * opacity,
        ..c
    };
    let ink = style.stroke.unwrap_or_else(|| fade(palette::text()));
    let (length, width, inset) = shape_size(spec);
    let lx = length * 0.5;
    let ax = match spec.anchor {
        Anchor::Center => 0.0,
        Anchor::Tip => lx,
        Anchor::Base => -lx,
    };
    let ex = if spec.reversed {
        (-tangent.0, -tangent.1)
    } else {
        tangent
    };
    let left = (-ex.1, ex.0);
    let ey = if spec.flip { (-left.0, -left.1) } else { left };
    let cmds = outline(spec.kind, length, width, inset);
    let solid = is_solid(spec.kind);
    let fill = match spec.fill {
        Some(None) => None,
        Some(Some(c)) => Some(Paint::Solid(fade(c))),
        None if solid => Some(Paint::Solid(ink)),
        None => None,
    };
    let stroke = match spec.stroke {
        Some(None) => None,
        Some(Some(c)) => Some(fade(c)),
        None if solid => {
            if spec.line_width.is_some() {
                Some(ink)
            } else {
                None
            }
        }
        None => Some(ink),
    };
    let width = spec.line_width.unwrap_or(style.width);
    let mark_style = Style {
        stroke,
        fill,
        width,
        ..Style::default()
    };
    Prepared {
        cmds,
        style: mark_style,
        lx,
        ax,
        slant: spec.slant,
        ex,
        ey,
    }
}

/// Places `specs` on `path`, returning the drawn items and any path trim.
///
/// Positions are measured on the path as written, before any trim this call
/// reports; the caller applies the trim to the host item.
pub fn place(
    path: &Path,
    style: &Style,
    specs: &[Spec],
    opacity: f32,
) -> Result<Placed, String> {
    let sampler = geom::PathSampler::new(path);
    let total = sampler.total;
    if !total.is_finite() || total <= 0.0 {
        return Err("`mark` requires a path with positive length".into());
    }
    let mut items = Vec::with_capacity(specs.len());
    let mut trim_start = None;
    let mut trim_end = None;
    for (i, spec) in specs.iter().enumerate() {
        let error = |msg: String| {
            if specs.len() > 1 {
                format!("{msg} in `mark` item {}", i + 1)
            } else {
                msg
            }
        };
        if path.closed && spec.shorten.is_some() {
            return Err(error(
                "A mark cannot shorten a closed path. It has no ends.".into(),
            ));
        }
        let distance = match spec.position {
            Position::Fraction(f) => f * total,
            Position::Length(d) if d > total => {
                return Err(error(format!(
                    "A mark at {d}px is past the path's end ({total}px)"
                )));
            }
            Position::Length(d) => d,
        };
        let hit = sampler.at_distance(distance).ok_or_else(|| {
            error("A mark cannot be placed on a path with no direction".into())
        })?;
        let (item, lx, ax) = at_point(spec, style, hit, opacity);
        items.push(item);
        if let Some(which) = spec.shorten {
            let direction = if spec.reversed { -1.0 } else { 1.0 };
            let center = distance - ax * direction;
            let (trim, end, cut) = match which {
                Shorten::Start => (&mut trim_start, "start", center + lx),
                Shorten::End => (&mut trim_end, "end", total - (center - lx)),
            };
            if trim.is_some() {
                return Err(error(format!(
                    "Only one mark may shorten the {end} of a path"
                )));
            }
            if cut < -1e-4 {
                return Err(error(format!(
                    "A mark at {distance}px cannot shorten the path's {end} by {}px",
                    -cut
                )));
            }
            *trim = Some(cut.max(0.0));
        }
    }
    let trim_start = trim_start.unwrap_or(0.0);
    let trim_end = trim_end.unwrap_or(0.0);
    if trim_start + trim_end >= total {
        return Err(format!(
            "Mark shortening removes {}px from a {}px path, leaving no path to draw",
            trim_start + trim_end,
            total
        ));
    }
    Ok(Placed {
        items,
        trim_start,
        trim_end,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_preserves_the_tip_proportions_and_clamps_an_explicit_inset() {
        let mut spec = shape("Stealth", Position::Fraction(0.)).unwrap();
        spec.length = Some(20.);
        spec.scale = 2.;
        assert_eq!(shape_size(&spec), (40., 30., 13.));
        spec.inset = Some(30.);
        spec.width = Some(3.);
        assert_eq!(shape_size(&spec), (40., 6., 40.));
        spec.inset = Some(-2.);
        assert_eq!(shape_size(&spec), (40., 6., 0.));
    }

    #[test]
    fn explicit_mark_ink_gets_opacity_once_and_inherited_ink_is_already_faded() {
        let ink = Rgba::with_alpha(1., 0., 0., 0.25);
        let style = Style {
            stroke: Some(ink),
            width: 3.,
            ..Style::default()
        };
        let mut spec = shape("kite", Position::Length(0.)).unwrap();
        let m = prepare(&spec, &style, (1., 0.), 0.5);
        assert_eq!(m.style.fill, Some(Paint::Solid(ink)));
        assert_eq!(m.style.stroke, None);
        spec.fill = Some(None);
        spec.stroke = Some(Some(ink));
        spec.line_width = Some(2.);
        let m = prepare(&spec, &style, (1., 0.), 0.5);
        assert_eq!(m.style.fill, None);
        assert_eq!(m.style.stroke.unwrap().a, 0.125);
        assert_eq!(m.style.width, 2.);
        spec.stroke = Some(None);
        spec.fill = Some(Some(ink));
        let m = prepare(&spec, &style, (1., 0.), 0.5);
        assert_eq!(m.style.stroke, None);
        assert_eq!(m.style.fill, Some(Paint::Solid(Rgba { a: 0.125, ..ink })));
    }

    #[test]
    fn named_marks_span_their_default_local_boxes() {
        use ShapeKind::*;
        for (name, kind, length, width) in [
            (" Circle ", Circle, 8., 8.),
            ("BOX", Square, 8., 8.),
            ("diamond", Diamond, 10., 8.),
            ("|", Bar, 0., 10.),
            ("triangle", Triangle, 10., 7.5),
            ("stealth", Stealth, 10., 7.5),
            ("Kite", Kite, 10., 5.),
            ("LaTeX", Latex, 10., 7.5),
            (">", To, 10., 8.),
        ] {
            let spec = shape(name, Position::Fraction(0.5)).unwrap();
            assert_eq!(spec.kind, kind);
            let m = prepare(&spec, &Style::default(), (1., 0.), 1.);
            let mut bounds = crate::Bounds::ORIGIN;
            for cmd in m.cmds {
                match cmd {
                    Cmd::Move(p) | Cmd::Line(p) | Cmd::Curve(_, _, p) => {
                        bounds.include(p)
                    }
                    Cmd::Close => {}
                }
            }
            assert_eq!(bounds.min, P::new(-length / 2., -width / 2.), "{name}");
            assert_eq!(bounds.max, P::new(length / 2., width / 2.), "{name}");
            assert_eq!(m.style.stroke.is_some(), matches!(kind, Bar | To));
        }
        assert_eq!(parse_kind("square"), parse_kind("box"));
        assert_eq!(parse_kind("bar"), parse_kind("|"));
        assert_eq!(parse_kind("to"), parse_kind(">"));
        assert!(parse_kind("triangle?").unwrap_err().contains("triangle?"));
    }

    #[test]
    fn reversed_and_flipped_marks_use_the_local_tangent_for_their_base() {
        let path = Path {
            segs: vec![geom::Seg::Line {
                a: P::new(2., 0.),
                b: P::new(2., 40.),
            }],
            closed: false,
        };
        let mut spec = shape("triangle", Position::Length(12.)).unwrap();
        spec.anchor = Anchor::Base;
        spec.length = Some(8.);
        spec.width = Some(4.);
        spec.reversed = true;
        spec.flip = true;
        spec.slant = 0.5;
        spec.line_width = Some(1.);
        spec.shorten = Some(Shorten::Start);
        let mut last = shape("circle", Position::Fraction(0.75)).unwrap();
        last.shorten = Some(Shorten::End);
        let placed = place(&path, &Style::default(), &[spec, last], 1.).unwrap();
        assert_eq!((placed.trim_start, placed.trim_end), (12., 14.));
        let Item::Path { subpaths, style } = &placed.items[0] else {
            panic!()
        };
        let mark = &subpaths[0];
        assert_eq!(mark.start, P::new(2., 4.));
        assert_eq!(
            mark.segs,
            [
                crate::Seg::Line(P::new(0., 11.)),
                crate::Seg::Line(P::new(4., 13.))
            ]
        );
        assert!(style.fill.is_some() && style.stroke.is_some());
    }

    #[test]
    fn a_zero_cut_still_claims_the_end_and_errors_keep_the_member_index() {
        let mut path = Path {
            segs: vec![geom::Seg::Line {
                a: P::new(0., 0.),
                b: P::new(16., 0.),
            }],
            closed: false,
        };
        let mut end = shape("bar", Position::Length(16.)).unwrap();
        end.shorten = Some(Shorten::End);
        let style = Style::default();
        let one = |path: &Path, spec: &Spec| {
            place(path, &style, std::slice::from_ref(spec), 1.)
        };
        assert_eq!(one(&path, &end).unwrap().trim_end, 0.);
        let err = place(&path, &style, &[end.clone(), end.clone()], 1.).unwrap_err();
        assert!(err.contains("Only one") && err.ends_with("item 2"), "{err}");
        path.closed = true;
        assert!(one(&path, &end).unwrap_err().contains("closed"));
        path.closed = false;
        end.position = Position::Length(17.);
        assert!(one(&path, &end).unwrap_err().contains("past"));
        let mut whole = shape("circle", Position::Length(4.)).unwrap();
        whole.shorten = Some(Shorten::End);
        assert!(one(&path, &whole).unwrap_err().contains("leaving no path"));
        path.segs.clear();
        assert!(one(&path, &whole).unwrap_err().contains("positive length"));
    }
}
