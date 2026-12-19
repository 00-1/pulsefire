//! Cross from OpenXR into the monotonic timeline used by the audio anchor.
//! A missing conversion says nothing about the distance between the epochs.

/// For input, the observation is the sync that returned this edge. For
/// display, it is the current frame, with no guessed prediction lead.
pub(crate) fn mono_ns(xr_ns: i64, offset: Option<i64>, observed_ns: i64) -> i64 {
    offset.map_or(observed_ns, |o| xr_ns + o)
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
    (now, mono_ns(display_xr, offset, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::clock::Anchor;

    const MS: i64 = 1_000_000;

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
