//! Cross from OpenXR into the monotonic timeline used by the audio anchor.
//! A missing conversion says nothing about the distance between the epochs.

/// For input, the observation is the sync that returned this edge. For
/// display, it is the current frame, with no guessed prediction lead.
///
/// An edge that its sync cannot have returned, from the future or from long
/// before, has a garbage stamp and counts as observed: judged as it stands,
/// one could miss every note left in the song.
pub(crate) fn mono_ns(xr_ns: i64, offset: Option<i64>, observed_ns: i64) -> i64 {
    let at = raw_ns(xr_ns, offset, observed_ns);
    let age = i128::from(observed_ns) - i128::from(at);
    if (-EDGE_AHEAD_NS..=EDGE_AGE_NS).contains(&age) {
        at
    } else {
        observed_ns
    }
}

/// A stamp may lead its sync by the error of the conversion between clocks.
const EDGE_AHEAD_NS: i128 = 50_000_000;
/// And lag it by the longest stall a run could survive.
const EDGE_AGE_NS: i128 = 10_000_000_000;

fn raw_ns(xr_ns: i64, offset: Option<i64>, observed_ns: i64) -> i64 {
    offset.map_or(observed_ns, |o| xr_ns.saturating_add(o))
}

/// The game arms at the first frame's `now_ns`. Include every sync that
/// could have supplied PLAY or RESUME, even if it followed the audio read.
/// Keep the original frame start for performance measurements.
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
pub(crate) fn frame_times(
    start_ns: i64,
    synced_ns: i64,
    display_xr: i64,
    offset: Option<i64>,
) -> (i64, i64) {
    let now = start_ns.max(synced_ns);
    (now, raw_ns(display_xr, offset, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::clock::Anchor;

    const MS: i64 = 1_000_000;

    #[test]
    fn an_edge_with_a_garbage_stamp_counts_as_observed() {
        let (sync, off) = (40_000 * MS, Some(7_000 * MS));
        for wild in [i64::MIN, 0, sync, i64::MAX, 33_000 * MS + 51 * MS, 33_000 * MS - 10_001 * MS] {
            assert_eq!(mono_ns(wild, off, sync), sync, "{wild}");
        }
        for (xr, at) in [(33_000, 40_000), (33_002, 40_002), (32_989, 39_989), (24_000, 31_000)] {
            assert_eq!(mono_ns(xr * MS, off, sync), at * MS, "a real edge keeps its own time");
        }
        assert_eq!(frame_times(sync, sync, 33_500 * MS, off).1, 40_500 * MS, "a late display is no edge");
    }

    #[test]
    fn frame_input_maps_the_edge_and_display_or_uses_their_observations() {
        let audio = Anchor {
            epoch: 1,
            frame: 48_000,
            ns: 40_000 * MS,
            origin: 0,
            rate: 48_000,
        };
        for xr in [3_000 * MS, 90_000 * MS] {
            let sync = audio.ns + 2 * MS;
            for offset in [Some(audio.ns - xr), None] {
                let press = mono_ns(xr, offset, sync);
                let release = mono_ns(xr + 6 * MS, offset, sync + 8 * MS);
                let (now, display) = frame_times(audio.ns, sync, xr + 11 * MS, offset);
                assert!(
                    press <= now,
                    "a menu press must not pass the new run's arming cut"
                );
                assert_eq!(
                    audio.song_frame(press),
                    if offset.is_some() { 48_000 } else { 48_096 }
                );
                assert_eq!(
                    audio.song_frame(release),
                    if offset.is_some() { 48_288 } else { 48_480 }
                );
                assert_eq!(
                    audio.song_frame(display),
                    if offset.is_some() { 48_528 } else { 48_096 }
                );
            }
        }
        assert_eq!(
            frame_times(10, 8, 42, None),
            (10, 10),
            "a slow poll cannot stall play"
        );
    }
}
