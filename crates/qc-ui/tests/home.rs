//! Lưới ghim: xếp ô, đi bằng mũi tên, cuộn.

use Arrow::*;
use Place::*;
use qc_ui::home::*;

/// Vùng dành cho bảng: 8 dòng.
const ROOM: i32 = 8 * ROW;

#[test]
fn tiles_never_overlap_and_stay_inside() {
    for groups in [&[][..], &[0], &[1], &[7], &[8], &[21], &[200], &[3, 0, 9, 7]] {
        let recents = recent_room(groups, ROOM);
        let l = layout(groups, recents);
        assert_eq!(l.tiles.len(), groups.iter().sum::<usize>());
        assert_eq!(l.titles.len(), groups.len().max(1));
        let mut all: Vec<_> = l.titles.iter().chain(&l.tiles).chain(&l.recent_title).chain(&l.recents).collect();
        for dpi in [96, 120, 144, 168, 192] {
            let px = |n| scale(n, dpi);
            for a in &all {
                assert!(a.left >= 0 && px(a.right) <= px(WIDTH) && a.bottom <= l.height && px(a.top) < px(a.bottom));
            }
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let across = px(a.left) < px(b.right) && px(b.left) < px(a.right);
                    assert!(!(across && px(a.top) < px(b.bottom) && px(b.top) < px(a.bottom)), "{a:?} {b:?}");
                }
            }
        }
        all.clear();
        assert!(recents == 0 || l.height <= ROOM, "{groups:?}: phần mở gần đây phải vừa chỗ còn lại");
    }
}

#[test]
fn recent_items_take_what_the_grid_leaves() {
    assert_eq!(recent_room(&[], ROOM), 6);
    assert_eq!(recent_room(&[7], ROOM), 5);
    assert_eq!(recent_room(&[14, 7], ROOM), 1);
    assert_eq!(recent_room(&[200], ROOM), 0);
}

#[test]
fn arrows_walk_the_grid_then_the_recent_list() {
    // Nhóm đầu 2 hàng (7 + 3 ô), nhóm giữa trống, nhóm cuối 2 ô.
    let groups = [10, 0, 2];
    let go = |from, arrow| go(&groups, 2, from, arrow);
    assert_eq!(go(Tile(0), Right), Some(Tile(1)));
    assert_eq!(go(Tile(9), Right), Some(Tile(10)), "sang nhóm sau");
    assert_eq!(go(Tile(11), Right), None);
    assert_eq!(go(Tile(0), Left), None);
    assert_eq!(go(Tile(1), Down), Some(Tile(8)));
    assert_eq!(go(Tile(6), Down), Some(Tile(9)), "hàng dưới ngắn hơn");
    assert_eq!(go(Tile(9), Down), Some(Tile(11)));
    assert_eq!(go(Tile(11), Down), Some(Recent(0)));
    assert_eq!(go(Recent(0), Down), Some(Recent(1)));
    assert_eq!(go(Recent(1), Down), None);
    assert_eq!(go(Recent(1), Up), Some(Recent(0)));
    assert_eq!(go(Recent(0), Up), Some(Tile(10)));
    assert_eq!(go(Tile(8), Up), Some(Tile(1)));
    assert_eq!(go(Tile(3), Up), None, "hàng đầu: để mở lịch sử");
    assert_eq!(go(Recent(0), Left), None);
}

#[test]
fn every_tile_is_reachable_with_down_and_right() {
    for groups in [vec![1], vec![7], vec![8], vec![21], vec![200], vec![1, 7, 8]] {
        let mut seen = vec![Tile(0)];
        let mut at = Tile(0);
        while let Some(next) = go(&groups, 0, at, Right) {
            seen.push(next);
            at = next;
        }
        assert_eq!(seen.len(), groups.iter().sum::<usize>());
        for from in seen {
            for arrow in [Up, Down, Left, Right] {
                assert_ne!(go(&groups, 0, from, arrow), Some(from));
            }
        }
    }
    assert_eq!(go(&[], 0, Recent(0), Up), None);
}

#[test]
fn scrolling_moves_only_as_far_as_needed() {
    let l = layout(&[200], 0);
    let last = *l.tiles.last().unwrap();
    let down = follow(0, last, ROOM);
    assert_eq!(down, l.height - ROOM);
    assert_eq!(follow(down, last, ROOM), down);
    assert_eq!(follow(down, l.tiles[0], ROOM), l.tiles[0].top);
    assert_eq!(follow(0, l.tiles[0], ROOM), 0);
}
