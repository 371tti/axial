use super::*;
use crate::Content;

const SIZE: [u32; 2] = [64, 64];
type Item = DrawItem<History>;

impl Image for History {
    fn size(&self) -> [u32; 2] {
        SIZE
    }
    fn is_opaque(&self) -> bool {
        false
    }
    fn history(&self) -> &History {
        self
    }
}

fn observe<'a>(scene: &'a mut Composition, items: &[Item], cursors: Option<usize>) -> Changes<'a> {
    scene.update(SIZE, items, cursors, 0, |_| ShaderEffect::Static)
}

fn solid(rect: [f32; 4], color: f32) -> Item {
    Item::new(rect, Content::Solid([color, 0., 0., 1.]))
}

#[test]
fn slow_copy_and_scanout_keep_independent_baselines() {
    let mut scene = Composition::default();
    let mut items = [Item::new(
        [0., 0., 64., 64.],
        Content::Texture(History::default(), 1.),
    )];
    let first = observe(&mut scene, &items, None).revision();
    let mut last = first;
    for i in 0..9 {
        let Content::Texture(image, _) = &mut items[0].content else {
            unreachable!()
        };
        let x = 2 + 4 * i;
        image.advance(Region::new(&[[x, 3, x + 1, 4]]));
        let change = observe(&mut scene, &items, None);
        assert_eq!(change.damage(Some(last)).rects(), &[[x - 1, 2, x + 2, 5]]);
        if i == 7 {
            assert_eq!(change.damage(Some(first)).byte_len(), 8 * 3 * 3 * 4);
        }
        last = change.revision();
    }
    let change = observe(&mut scene, &items, None);
    assert!(change.damage(Some(last)).rects().is_empty());
    assert_eq!(change.damage(Some(first)).rects(), &[[0, 0, 64, 64]]);
}

#[test]
fn cursor_history_expires_only_for_consumers_that_show_it() {
    let mut scene = Composition::default();
    let mut cursor = [solid([0., 3., 2., 2.], 1.)];
    let display = observe(&mut scene, &cursor, Some(0)).revision();
    let clean = observe(&mut scene, &[], None);
    assert_eq!(clean.damage(Some(display)).rects(), &[[0, 3, 2, 5]]);
    let copy = clean.revision();

    for x in 1..=9 {
        cursor[0].rect[0] = x as f32;
        let moved = observe(&mut scene, &cursor, Some(0));
        assert_eq!(moved.damage(Some(copy)).rects(), &[[x, 3, x + 2, 5]]);
        let trail = moved.damage(Some(display));
        if x <= 8 {
            assert_eq!(trail.rects(), &[[0, 3, x + 2, 5]]);
        } else {
            assert_eq!(trail.rects(), &[[0, 0, 64, 64]]);
        }
        assert_eq!(observe(&mut scene, &[], None).revision(), copy);
    }
}

#[test]
fn reordering_repaints_only_the_overlap_and_draws_its_visible_layers() {
    let mut scene = Composition::default();
    let mut items = vec![
        solid([-1., 0., 5., 4.], 0.25),
        solid([2., 1., 5., 4.], 0.5),
        solid([0., 0., 4., 4.], 0.75),
    ];
    let first = observe(&mut scene, &items, None).revision();
    items[0] = solid(items[0].rect, 1.);
    assert_eq!(observe(&mut scene, &items, None).revision(), first);

    items.swap(1, 2);
    let raised = observe(&mut scene, &items, None);
    let overlap = raised.damage(Some(first));
    assert_eq!(overlap.rects(), &[[2, 1, 4, 4]]);
    assert_eq!(&*raised.draw_masks(&overlap), &[0, 0, 1]);

    let previous = raised.revision();
    items.remove(1);
    let revealed = observe(&mut scene, &items, None);
    let damage = revealed.damage(Some(previous));
    assert_eq!(damage.rects(), &[[0, 0, 4, 4]]);
    assert_eq!(&*revealed.draw_masks(&damage), &[1, 1]);
}

#[test]
fn disjoint_hidden_edits_do_not_wake_the_output() {
    // Each stripe has a matching cover. The gaps are wider than the changes.
    let mut items: Vec<_> = (0..100)
        .map(|x| solid([(x * 3) as f32, 0., 1., 4.], 1.))
        .collect();
    items.extend_from_within(..);
    let mut scene = Composition::default();
    let update = |scene: &mut Composition, items: &[Item]| {
        scene
            .update([300, 4], items, None, 0, |_| ShaderEffect::Static)
            .revision()
    };
    let first = update(&mut scene, &items);
    for item in &mut items[..100] {
        item.content = Content::Solid([0., 0., 0., 1.]);
    }
    assert_eq!(update(&mut scene, &items), first);

    // The changed cover itself stays visible.
    items[105].content = Content::Solid([0., 1., 0., 1.]);
    let shown = scene.update([300, 4], &items, None, 0, |_| ShaderEffect::Static);
    assert_eq!(shown.damage(Some(first)).rects(), &[[15, 0, 16, 4]]);
}

#[test]
fn moving_behind_a_cover_repaints_only_exposed_pixels() {
    let mut scene = Composition::default();
    let mut items = [solid([2., 0., 8., 4.], 0.25), solid([0., 0., 16., 4.], 1.)];
    let first = observe(&mut scene, &items, None).revision();
    items[0].rect[0] = 6.;
    assert_eq!(observe(&mut scene, &items, None).revision(), first);

    items[0].rect[0] = 12.;
    let exposed = observe(&mut scene, &items, None);
    assert_eq!(exposed.damage(Some(first)).rects(), &[[16, 0, 20, 4]]);
    let previous = exposed.revision();
    let revealed = observe(&mut scene, &items[..1], None);
    assert_eq!(revealed.damage(Some(first)).rects(), &[[0, 0, 20, 4]]);
    let damage = revealed.damage(Some(previous));
    assert_eq!(damage.rects(), &[[0, 0, 16, 4]]);
    assert_eq!(&*revealed.draw_masks(&damage), &[1]);
}
