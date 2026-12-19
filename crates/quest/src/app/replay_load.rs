//! Admission checks shared by WATCH and rival pace workers.
use super::{CountIn, Prepared, Replay, TAIL_SECS};
use pulsefire_core::judge::{Input, InputKind};

/// Why a saved best did not play.
#[derive(Debug, PartialEq)]
pub(super) enum Refused {
    /// Nothing wrong with the file itself (a read that failed): the next
    /// try may work.
    Retry(String),
    /// This file can never play here: damaged, of an older chart, or
    /// recorded at another output rate (ours is fixed).
    Stale(String),
}

pub(super) fn decode(bytes: &[u8], prep: &Prepared, rate: u32) -> Result<Replay, Refused> {
    let r = Replay::from_bytes(bytes).map_err(|e| Refused::Stale(format!("{e:?}")))?;
    if r.header.rate != rate {
        return Err(Refused::Stale("rate changed".into()));
    }
    // Leave an extra second for a dropped final poll and calibration.
    let end = prep.end_frame + ((TAIL_SECS + 1.0) * f64::from(rate)) as i64;
    check(&r.inputs, CountIn::opening(prep, rate).start(), end, rate).map_err(|e| Refused::Stale(e.into()))?;
    Ok(r)
}

// The byte limit alone permits almost half a million shots in one XR
// frame. WATCH drains records in file order, so a pause followed by a
// rewind costs one burst at the latest frame reached. Never sort the file
// or give credit twice for crossing the same stretch of song.
//
// Allow 2048 samples/s (two hands and head at 250 Hz leave ample room
// for edges), banking two seconds for rewinds. Presses also trace rays,
// produce outcomes and queue feedback: allow up to 128 together.
fn check(inputs: &[Input], mut reached: i64, end: i64, rate: u32) -> Result<(), &'static str> {
    let rate = i64::from(rate);
    let capacity = 4096 * rate;
    let mut credit = capacity;
    for e in inputs {
        if e.frame > end {
            return Err("input beyond song");
        }
        if e.frame > reached {
            credit = capacity.min(credit + (e.frame - reached).min(2 * rate) * 2048);
            reached = e.frame;
        }
        credit -= if e.kind == InputKind::Press {
            32 * rate
        } else {
            rate
        };
        if credit < 0 {
            return Err("excessive replay burst");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::{
        chart::Hand,
        geom::{Ray, Vec3},
    };

    #[test]
    fn credit_tracks_watch_time_across_polls_and_rewinds() {
        let mut e = Input {
            frame: 0,
            kind: InputKind::Press,
            hand: Hand::Left,
            ray: Ray {
                origin: Vec3::ZERO,
                dir: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -1.0,
                },
            },
        };
        for hz in [72, 90, 120, 250] {
            let mut track = Vec::new();
            for second in [0, 1, 2, 1, 2, 3, 4, 5] {
                for poll in 0..hz {
                    e.frame = second * 44100 + poll * 44100 / hz;
                    track.extend(
                        [Input {
                            kind: InputKind::Aim,
                            ..e
                        }; 2],
                    );
                    if poll % 10 == 0 {
                        track.push(e);
                    }
                }
            }
            assert!(check(&track, 0, 6 * 44100, 44100).is_ok());
        }
        let mut burst = [e; 129];
        burst[128].frame -= 44100;
        assert!(check(&burst[..128], 0, e.frame, 44100).is_ok());
        assert!(check(&burst, 0, e.frame, 44100).is_err());
        burst[128].frame = e.frame + 44100;
        assert!(check(&burst, 0, e.frame, 44100).is_err());
        assert!(check(&burst, 0, burst[128].frame, 44100).is_ok());
    }
}
