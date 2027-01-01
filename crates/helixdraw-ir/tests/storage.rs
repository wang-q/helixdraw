use helixdraw_ir::{Arrow, Heads, Item, Style, Tip};

#[test]
fn plain_items_do_not_reserve_eight_arrow_tips() {
    assert!(size_of::<Heads>() < size_of::<Tip>());
    assert!(size_of::<Style>() <= 256);
    assert!(size_of::<Item>() <= 320);
}

#[test]
fn editing_a_cloned_stack_preserves_the_original() {
    let mut original = Heads::NONE;
    original.end[0] = Tip::head(2.);
    original.nend = 1;
    let mut other = original.clone();
    assert!(std::ptr::eq(original.at(Arrow::End), other.at(Arrow::End)));
    other.end[0].length += 5.;
    assert_eq!(original.end[0], Tip::head(2.));
    assert_ne!(other.end[0], original.end[0]);
}

#[test]
fn explicit_empty_storage_has_the_same_value_as_an_unused_end() {
    let mut heads = Heads::NONE;
    heads.start = [Tip::SPACE; helixdraw_ir::MAX_TIPS].into();
    assert_eq!(heads, Heads::NONE);
    heads.end[0] = Tip::head(3.);
    heads.nend = 1;
    let mut copy = heads.clone();
    copy.start[0] = Tip::head(1.);
    assert!(std::ptr::eq(heads.at(Arrow::End), copy.at(Arrow::End)));
    assert_eq!(heads.start[0], Tip::SPACE);
}

#[test]
fn public_tip_counts_must_fit_the_stored_slots_at_each_end() {
    use helixdraw_ir::{MAX_TIPS, P};
    for (nstart, nend, valid) in [
        (MAX_TIPS, MAX_TIPS, true),
        (MAX_TIPS + 1, 0, false),
        (0, MAX_TIPS + 1, false),
    ] {
        let item = Item::Line {
            pts: vec![P::new(0., 0.), P::new(10., 0.)],
            closed: false,
            style: Style {
                arrow: Arrow::Both,
                heads: Heads {
                    nstart,
                    nend,
                    ..Heads::NONE
                },
                ..Default::default()
            },
        };
        assert_eq!(item.geometry_is_finite(), valid);
    }
}
