//! A marked curve exercises independent tip, stroke and marker paint.
use helixdraw::{
    geometry::{bounds_of, geom, mark, tips},
    ir::{Arrow, Dash, Drawing, Item, P, Rgba, Style, Tip, TipFill, font::Font},
    render::{pdf, svg},
};

fn marked_arch() -> Vec<Item> {
    let mut style = Style {
        stroke: Some(Rgba::rgb(0., 0., 0.)),
        width: 2.,
        dash: Dash::of(&[6., 2.]),
        arrow: Arrow::Both,
        ..Style::default()
    };
    style.heads.quick_start = true;
    style.heads.quick_end = true;
    style.heads.nstart = 1;
    style.heads.nend = 1;
    style.heads.start[0] = Tip {
        fill: TipFill::Colour(Rgba::rgb(1., 0., 0.)),
        ..Tip::head(2.)
    };
    style.heads.end[0] = Tip {
        fill: TipFill::Colour(Rgba::rgb(0., 0., 1.)),
        ..Tip::head(2.)
    };
    let curve = Item::Curve {
        p0: P::new(0., 0.),
        c1: P::new(0., 40.),
        c2: P::new(80., 40.),
        p3: P::new(80., 0.),
        style: style.clone(),
    };
    let path = geom::resolve(&curve).unwrap();
    let (left, right) = tips::shortening(&style.heads, style.arrow, style.width);
    // The triangle first covers the shaft when their half widths match.
    assert_eq!(left, right);
    assert!((left * 0.42 - style.width * 0.5).abs() < 1e-5);
    let mut diamond = mark::shape("diamond", mark::Position::Fraction(0.5)).unwrap();
    diamond.fill = Some(Some(Rgba::rgb(0., 1., 0.)));
    let placed = mark::place(&path, &style, &[diamond], 1.).unwrap();
    let mut items = vec![curve];
    items.extend(placed.items);
    items
}

#[test]
fn tips_extend_the_sides_and_the_midpoint_mark_extends_the_top() -> Result<(), String> {
    let items = marked_arch();
    let font = Font::builtin();
    let bounds = bounds_of(&items, font).unwrap();
    assert!(
        (bounds.min.x + 4.2).abs() < 0.001 && (bounds.max.x - 84.2).abs() < 0.001,
        "{bounds:?}"
    );
    assert!((bounds.max.y - 34.).abs() < 0.001, "{bounds:?}");
    let page = Drawing {
        font,
        items: &items,
        bounds,
    };
    let screen = svg::to_svg_with_options(page, Default::default())?;
    assert_eq!(screen.matches("stroke-dasharray").count(), 1);
    for color in ["#ff0000", "#0000ff", "#00ff00"] {
        assert_eq!(screen.matches(color).count(), 1, "{screen}");
    }
    let bytes = pdf::to_pdf(page)?;
    let print = String::from_utf8_lossy(&bytes);
    for fill in ["1 0 0 rg", "0 0 1 rg", "0 1 0 rg"] {
        assert!(print.contains(fill), "{fill}");
    }
    assert!(!print.contains("/Subtype /Image"));
    Ok(())
}

#[cfg(feature = "png")]
#[test]
fn raster_and_terminal_include_the_mark_above_the_curve() -> Result<(), String> {
    use helixdraw::render::{png, terminal};
    let items = marked_arch();
    let font = Font::builtin();
    let page = Drawing {
        items: &items,
        font,
        bounds: bounds_of(&items, font).unwrap(),
    };
    let all = png::to_png(page, 2)?;
    let without_mark = Drawing {
        items: &items[..1],
        ..page
    };
    assert_ne!(all, png::to_png(without_mark, 2)?);
    let layers = [
        png::Layer::Items(&items[..1]),
        png::Layer::Items(&items[1..]),
    ];
    assert_eq!(all, png::render(page, 2, &layers)?);

    let options = terminal::Options {
        color: true,
        ..Default::default()
    };
    let preview = terminal::render(page, &options)?;
    let ink_row =
        |rgb: &str| preview.lines().position(|line| line.contains(rgb)).unwrap();
    let green = ink_row("\x1b[38;2;0;255;0m");
    let red = ink_row("\x1b[38;2;255;0;0m");
    let blue = ink_row("\x1b[38;2;0;0;255m");
    assert!(green < red && green < blue);
    assert!(!terminal::render(without_mark, &options)?.contains("\x1b[38;2;0;255;0m"));
    Ok(())
}
