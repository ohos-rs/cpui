//! Tests of `region`.

use super::*;

fn r(x: i32, y: i32, w: i32, h: i32) -> IRect {
    IRect::new(x, y, w, h)
}

#[test]
fn keeps_up_to_three_separate_rects() {
    let mut region = Region::EMPTY;
    region.add(r(0, 0, 10, 10));
    region.add(r(100, 0, 10, 10));
    region.add(r(0, 100, 10, 10));
    assert_eq!(region.iter().count(), 3);
}

#[test]
fn extra_rect_merges_where_area_grows_least() {
    let mut region = Region::EMPTY;
    region.add(r(0, 0, 10, 10));
    for i in 1..MAX {
        region.add(r(i as i32 * 500, i as i32 * 500, 10, 10));
    }
    assert_eq!(region.iter().count(), MAX);
    region.add(r(12, 0, 10, 10));
    let rects: Vec<_> = region.iter().copied().collect();
    assert!(rects.contains(&r(0, 0, 22, 10)), "{rects:?}");
    assert_eq!(rects.len(), MAX);
}

#[test]
fn overlapping_rects_merge_so_no_pixel_is_painted_twice() {
    let mut region = Region::EMPTY;
    region.add(r(0, 0, 10, 10));
    region.add(r(100, 0, 10, 10));
    region.add(r(5, 5, 100, 2));
    let rects: Vec<_> = region.iter().copied().collect();
    assert_eq!(rects, vec![r(0, 0, 110, 10)]);
}

#[test]
fn contained_rects_do_not_take_a_slot() {
    let mut region = Region::EMPTY;
    region.add(r(0, 0, 100, 100));
    region.add(r(10, 10, 5, 5));
    region.add(r(0, 0, 0, 5));
    assert_eq!(region.iter().count(), 1);
}

#[test]
fn exact_edge_adjacent_rects_coalesce_without_extra_area() {
    let mut region = Region::EMPTY;
    region.add(r(0, 90, 200, 10));
    region.add(r(0, 80, 200, 10));
    region.add(r(0, 70, 200, 10));
    let rects: Vec<_> = region.iter().copied().collect();
    assert_eq!(rects, vec![r(0, 70, 200, 30)]);
    assert_eq!(region.area(), 200 * 30);

    // Non-aligned touching rects stay separate when slots remain.
    let mut separate = Region::EMPTY;
    separate.add(r(0, 0, 100, 10));
    separate.add(r(0, 10, 40, 10));
    assert_eq!(separate.iter().count(), 2);
}

#[test]
fn l_shaped_strip_and_scrollbar_trim_instead_of_bounding_box_explosion() {
    let strip = IRect::new(0, 88, 5528, 48);
    let thumb = IRect::new(5508, 115, 20, 1889);
    let exact = area(strip) + area(thumb) - area(strip.intersect(thumb));

    for order in [[strip, thumb], [thumb, strip]] {
        let mut region = Region::EMPTY;
        region.add(order[0]);
        region.add(order[1]);
        assert_eq!(region.area(), exact);
        let rects: Vec<_> = region.iter().copied().collect();
        assert_eq!(rects.len(), 2);
        assert!(rects[0].intersect(rects[1]).is_empty());
    }
}
