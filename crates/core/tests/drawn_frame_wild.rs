//! The visual offset applied to a display stamp the clock has pinned to an
//! end of `i64` (a garbage or wildly jumped stamp). Before, `drawn_frame`
//! added plainly: a test build panicked, and a release build wrapped a
//! far-future picture into the far past (and back), so the song cursor,
//! aim frame and beat pulse jumped to the other end of time.

use pulsefire_core::calibration::{drawn_frame, ms_to_frames, MAX_OFFSET_MS};

const RATE: u32 = 48_000;

fn offsets() -> impl Iterator<Item = i64> {
    [-MAX_OFFSET_MS, -1.0, 0.0, 1.0, MAX_OFFSET_MS].into_iter().map(|ms| ms_to_frames(ms, RATE))
}

#[test]
fn a_pinned_stamp_stays_at_its_end() {
    for off in offsets() {
        assert_eq!(drawn_frame(i64::MAX, off), if off < 0 { i64::MAX + off } else { i64::MAX }, "offset {off}");
        assert_eq!(drawn_frame(i64::MIN, off), if off > 0 { i64::MIN + off } else { i64::MIN }, "offset {off}");
        // Never crosses to the other side of zero.
        assert!(drawn_frame(i64::MAX, off) > 0 && drawn_frame(i64::MIN, off) < 0);
    }
}

#[test]
fn ordinary_stamps_move_by_the_offset_exactly() {
    for off in offsets() {
        for display in [-1_000_000, -1, 0, 1, 72_000, 48_000 * 3600] {
            assert_eq!(drawn_frame(display, off), display + off);
        }
    }
}

#[test]
fn offsets_far_outside_the_limit_saturate_too() {
    // A hand-edited settings value can be any size: the frame count it turns
    // into saturates, and so does the drawn frame.
    for ms in [f32::MAX, f32::INFINITY, 1e30] {
        assert_eq!(drawn_frame(1, ms_to_frames(ms, RATE)), i64::MAX);
        assert_eq!(drawn_frame(-1, ms_to_frames(-ms, RATE)), i64::MIN);
    }
    assert_eq!(drawn_frame(5, ms_to_frames(f32::NAN, RATE)), 5);
}
