//! Work at launch shared out over a few threads, while nothing plays yet.
//! Not for the frame loop or the audio callback: it allocates and spawns.

use std::sync::atomic::{AtomicUsize, Ordering};

/// Quest 3 gives an app a handful of cores; the rest of the launch runs too.
const THREADS: usize = 4;

/// `f(0)`, `f(1)`, … `f(n - 1)`, in that order whoever worked them out. The
/// caller works too, and alone if no thread can be started.
pub(crate) fn map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |p| p.get()).min(THREADS).min(n);
    over(threads, n, f)
}

fn over<T: Send>(threads: usize, n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break done;
            }
            done.push((i, f(i)));
        }
    };
    let mut all = std::thread::scope(|s| {
        let spawn = |_| std::thread::Builder::new().name("launch".into()).spawn_scoped(s, &work).ok();
        let others: Vec<_> = (1..threads).filter_map(spawn).collect();
        let mut all = work();
        for other in others {
            all.extend(other.join().unwrap_or_else(|p| std::panic::resume_unwind(p)));
        }
        all
    });
    all.sort_unstable_by_key(|a| a.0);
    all.into_iter().map(|a| a.1).collect()
}

#[test]
fn every_piece_of_work_is_done_once_and_comes_back_in_order() {
    for threads in [0, 1, 4] {
        for n in [0, 1, 3, 200] {
            let calls = AtomicUsize::new(0);
            let got = over(threads, n, |i| {
                calls.fetch_add(1, Ordering::Relaxed);
                // The early ones take longest.
                std::thread::sleep(std::time::Duration::from_micros(200 - i as u64));
                i * i
            });
            assert_eq!(got, (0..n).map(|i| i * i).collect::<Vec<_>>());
            assert_eq!(calls.into_inner(), n);
        }
    }
}
