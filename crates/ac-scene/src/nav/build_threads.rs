//! A chunk's columns and hops built on several threads at once ([`map_in_parallel`]).

/// Threads a chunk's columns and hops are built on: the M3 Pro's six performance cores, half
/// its twelve, leaving the frame and the other sessions theirs.
const BUILD_THREADS: usize = 6;
/// Pieces per thread `map_in_parallel` cuts its items into, so a thread done early takes more.
const PIECES_PER_THREAD: usize = 4;

/// `f` over `items` on up to [`BUILD_THREADS`] threads, the answers in `items`' order: a column's
/// nodes and a pair's hop are each the ground's alone, so the graph is the one built on one.
pub(super) fn map_in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = (cores / 2).clamp(1, BUILD_THREADS).min(items.len());
    if threads < 2 {
        return items.iter().map(f).collect();
    }
    let size = items.len().div_ceil(threads * PIECES_PER_THREAD);
    let pieces: Vec<&[T]> = items.chunks(size).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, Vec<R>)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(piece) = pieces.get(k) else {
                            return mine;
                        };
                        mine.push((k, piece.iter().map(&f).collect::<Vec<R>>()));
                    }
                })
            })
            .collect();
        // A panic in `f` is the build's own: carried on to the caller as it would be on one thread.
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    done.sort_by_key(|d| d.0);
    done.into_iter().flat_map(|d| d.1).collect()
}
