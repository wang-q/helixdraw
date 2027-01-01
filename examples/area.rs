//! Draw a disk and typeset its area without parsing any source language.
use helixdraw::{
    geometry::bounds_of,
    ir::{
        Drawing, Item, MathStyle, P, Paint, Rgba, Style,
        font::{Cut, Face, Font},
        layout::{Align, map_row_points},
    },
    render::svg,
    typeset::{
        fragment::{Options, Part, typeset},
        node::{Glyph, Mode, Node},
    },
};

fn symbol(ch: char) -> Node {
    Node::Ord {
        glyph: Glyph::new(ch),
        mode: Mode::Math,
    }
}

fn main() -> Result<(), String> {
    let font = Font::builtin();
    let color = Rgba::rgb(0.14, 0.43, 0.53);
    let radius = 28.;
    let mut items = vec![Item::Circle {
        center: P::new(0., 0.),
        r: radius,
        style: Style {
            stroke: Some(color),
            width: 2.,
            fill: Some(Paint::Solid(Rgba::with_alpha(0.19, 0.69, 0.66, 0.3))),
            ..Style::default()
        },
    }];

    let squared = Node::SupSub {
        base: Some(Box::new(symbol('r'))),
        sup: Some(Box::new(symbol('2'))),
        sub: None,
    };
    let caption = [
        Part::Text("Area = "),
        Part::Math {
            source: "",
            style: MathStyle::Inline,
            body: vec![symbol('π'), squared],
        },
    ];
    let block = typeset(
        &caption,
        Options {
            font,
            face: Face::Ui,
            cut: Cut::Plain,
            size: 22.,
            color,
            width: None,
            align: Align::Left,
        },
    )?;

    // The first baseline starts at (0, 0). Center the caption next to the disk.
    let offset = -block.measure().half;
    for (mut item, _) in block.into_row().items {
        map_row_points(&mut item, |p| p.shifted(radius + 16., offset));
        items.push(item);
    }
    let bounds = bounds_of(&items, font).ok_or("Empty drawing")?.grow(8.);
    let page = Drawing {
        items: &items,
        bounds,
        font,
    };
    let xml = svg::to_svg_with_options(page, Default::default())?;
    print!(
        "{}",
        svg::with_alt(xml, "A disk of radius r has area πr².")?
    );
    Ok(())
}
