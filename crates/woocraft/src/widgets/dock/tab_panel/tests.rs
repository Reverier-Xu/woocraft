use super::is_vertical_rail;
use crate::Placement;

/// Regression guard: the rail runs perpendicular to the bar, so side
/// placements stack vertically and top/bottom placements run horizontally.
#[test]
fn vertical_rail_follows_side_placement() {
  assert!(is_vertical_rail(Placement::Left));
  assert!(is_vertical_rail(Placement::Right));
  assert!(!is_vertical_rail(Placement::Top));
  assert!(!is_vertical_rail(Placement::Bottom));
}
