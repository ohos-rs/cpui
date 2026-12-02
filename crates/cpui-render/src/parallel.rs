//! Row-band parallelism over the caller and a few lazily created helper threads.
//!
//! The pool runs one job at a time; jobs submitted meanwhile run serially on their submitter.
#![allow(unsafe_code)]

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

/// Maximum threads, including the caller.
const MAX_THREADS: usize = 4;

/// Minimum work per band, in overwritten pixels.
const MIN_BAND_PIXELS: usize = 1 << 20;

/// Minimum pixels moved per row band before vertical scroll blitting runs in parallel.
const MIN_SCROLL_PIXELS: usize = 1 << 20;

/// Maximum seam pixels backed up across band boundaries (4 MB at 4 bytes/pixel).
const MAX_SEAM_PIXELS: usize = 1 << 20;

/// Helper stack size in bytes; helpers only run pixel loops.
const STACK_SIZE: usize = 256 << 10;

/// Calls `run` once for each index in `0..count`.
#[derive(Clone, Copy)]
struct Job {
    run: &'static (dyn Fn(usize) + Sync),
    count: usize,
}

/// The current job and its state.
#[derive(Default)]
struct Slot {
    job: Option<Job>,
    serial: u64,
    /// Helpers on the job.
    active: usize,
    /// A helper's panic payload, rethrown by the submitter.
    panic: Option<Box<dyn std::any::Any + Send>>,
}

struct Pool {
    slot: Mutex<Slot>,
    /// A new job.
    wake: Condvar,
    /// A helper left the job.
    idle: Condvar,
    /// Next unclaimed index.
    next: AtomicUsize,
    /// Held by the one submitter using the helpers.
    gate: Mutex<()>,
    /// Number of helpers.
    helpers: usize,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` with a single core or when no thread can be created.
fn pool() -> Option<&'static Pool> {
    static POOL: OnceLock<Option<&'static Pool>> = OnceLock::new();
    *POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let wanted = cores.min(MAX_THREADS).saturating_sub(1);
        if wanted == 0 {
            return None;
        }
        let pool: &'static mut Pool = Box::leak(Box::new(Pool {
            slot: Mutex::default(),
            wake: Condvar::new(),
            idle: Condvar::new(),
            next: AtomicUsize::new(0),
            gate: Mutex::new(()),
            helpers: 0,
        }));
        // Count the threads and set `pool` before sending it to them.
        let handles: Vec<_> = (0..wanted)
            .map(|_| std::sync::mpsc::sync_channel::<&'static Pool>(1))
            .filter_map(|(send, receive)| {
                let builder = std::thread::Builder::new()
                    .name("cpui-paint".to_owned())
                    .stack_size(STACK_SIZE);
                let spawned = builder.spawn(move || {
                    if let Ok(pool) = receive.recv() {
                        work(pool);
                    }
                });
                spawned.ok().map(|_| send)
            })
            .collect();
        pool.helpers = handles.len();
        let pool: &'static Pool = pool;
        for send in handles {
            let _ = send.send(pool);
        }
        (pool.helpers > 0).then_some(pool)
    })
}

/// Returns the usable threads, creating helpers on first use.
pub(crate) fn threads() -> usize {
    pool().map_or(1, |pool| pool.helpers + 1)
}

fn claim(pool: &Pool, job: Job) {
    loop {
        let index = pool.next.fetch_add(1, Ordering::Relaxed);
        if index >= job.count {
            break;
        }
        (job.run)(index);
    }
}

fn work(pool: &'static Pool) {
    /// Decrements the count and notifies the submitter, even on panic.
    struct Leave(&'static Pool);
    impl Drop for Leave {
        fn drop(&mut self) {
            lock(&self.0.slot).active -= 1;
            self.0.idle.notify_all();
        }
    }

    let mut seen = 0;
    loop {
        let job = {
            let mut slot = lock(&pool.slot);
            loop {
                match slot.job {
                    Some(job) if slot.serial != seen => {
                        seen = slot.serial;
                        slot.active += 1;
                        break job;
                    }
                    _ => slot = pool.wake.wait(slot).unwrap_or_else(PoisonError::into_inner),
                }
            }
        };
        let _leave = Leave(pool);
        // Keep the helper alive; the submitter rethrows.
        let claimed = std::panic::catch_unwind(AssertUnwindSafe(|| claim(pool, job)));
        if let Err(payload) = claimed {
            lock(&pool.slot).panic.get_or_insert(payload);
        }
    }
}

/// Calls `f` for each index in `0..count` across threads and waits for all.
fn run(count: usize, f: &(dyn Fn(usize) + Sync)) {
    /// Withdraws the job and waits for helpers to leave.
    struct Finish<'p>(&'p Pool);
    impl Drop for Finish<'_> {
        fn drop(&mut self) {
            let mut slot = lock(&self.0.slot);
            slot.job = None;
            while slot.active > 0 {
                slot = (self.0.idle.wait(slot)).unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    let serial = || (0..count).for_each(f);
    let Some(pool) = pool().filter(|_| count > 1) else {
        return serial();
    };
    let Ok(_gate) = pool.gate.try_lock() else {
        return serial();
    };
    // SAFETY: only the lifetime is extended. `Finish` withdraws the job and waits, even on panic,
    // for every helper holding it (they register under the `slot` lock before reading it), so `f`
    // stays valid while called.
    let run = unsafe {
        std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(f)
    };
    let job = Job { run, count };
    pool.next.store(0, Ordering::Relaxed);
    {
        let mut slot = lock(&pool.slot);
        slot.job = Some(job);
        slot.serial += 1;
        slot.panic = None;
    }
    pool.wake.notify_all();
    let finish = Finish(pool);
    claim(pool, job);
    drop(finish);
    if let Some(payload) = lock(&pool.slot).panic.take() {
        std::panic::resume_unwind(payload);
    }
}

/// Splits `px`, rows of `stride` pixels, into at most `threads` row bands and calls
/// `f(first_row, band)` for each.
///
/// `work` is in overwritten pixels and limits the band count to `work / MIN_BAND_PIXELS`. A
/// single band runs on the caller.
pub(crate) fn bands(
    px: &mut [u32],
    stride: usize,
    threads: usize,
    work: usize,
    f: impl Fn(usize, &mut [u32]) + Sync,
) {
    /// Start of `px`.
    struct Base(*mut u32);
    // SAFETY: threads access only disjoint bands through it, as argued below.
    unsafe impl Sync for Base {}
    impl Base {
        /// Makes the closure capture `Base` rather than the raw pointer.
        fn at(&self, offset: usize) -> *mut u32 {
            self.0.wrapping_add(offset)
        }
    }

    let rows = px.len().checked_div(stride).unwrap_or(0);
    let count = threads.min(work / MIN_BAND_PIXELS).min(rows);
    if count <= 1 {
        return f(0, px);
    }
    // Split into finer strips per worker so dynamic claiming rebalances across big.LITTLE cores
    // and non-uniform UI density.
    let per = rows.div_ceil((count * 4).min(rows));
    let bands = rows.div_ceil(per);
    let (base, len) = (Base(px.as_mut_ptr()), px.len());
    run(bands, &|index| {
        let start = index * per * stride;
        // The last band takes the remainder.
        let end = if index + 1 == bands {
            len
        } else {
            ((index + 1) * per * stride).min(len)
        };
        if start >= end {
            return;
        }
        // SAFETY: `px` is exclusively borrowed until `run` returns. Indices are claimed once,
        // and each `start..end` lies within `px`, disjoint from the others, so no slices alias.
        let band = unsafe { std::slice::from_raw_parts_mut(base.at(start), end - start) };
        f(index * per, band);
    });
}

/// Shifts rows `[dst_y0, dst_y1)` vertically by non-zero `dy` (`src_y = dst_y - dy`) for columns
/// `[x0, x0 + width)` in parallel contiguous row bands, backing up the `(tiles - 1) * |dy|` seam
/// rows into `seam` so each worker runs contiguous memory copies with full prefetcher efficiency.
///
/// Returns `false` when serial `copy_within` is preferable (small area, large shift, or seam cap
/// exceeded), leaving `px` untouched.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scroll_vertical(
    px: &mut [u32],
    stride: usize,
    threads: usize,
    x0: usize,
    width: usize,
    dst_y0: usize,
    dst_y1: usize,
    dy: i32,
    seam: &mut Vec<u32>,
) -> bool {
    let rows = dst_y1.saturating_sub(dst_y0);
    let shift = dy.unsigned_abs() as usize;
    if shift == 0 || threads <= 1 || width == 0 || rows == 0 {
        return false;
    }
    let work = width.saturating_mul(rows);
    let tiles = threads.min(work / MIN_SCROLL_PIXELS).min(MAX_THREADS);
    if tiles <= 1 {
        return false;
    }
    let band = rows.div_ceil(tiles);
    let last_rows = rows.saturating_sub((tiles - 1) * band);
    if band <= shift.saturating_mul(2) || last_rows < shift {
        return false;
    }
    let seam_per = shift.saturating_mul(width);
    let seam_total = (tiles - 1).saturating_mul(seam_per);
    if seam_total == 0 || seam_total > MAX_SEAM_PIXELS {
        return false;
    }
    let (Ok(src_y0), Ok(src_y1)) = (
        usize::try_from(dst_y0 as isize - dy as isize),
        usize::try_from(dst_y1 as isize - dy as isize),
    ) else {
        return false;
    };
    let max_row = dst_y1.max(src_y1);
    if max_row == 0 || (max_row - 1).saturating_mul(stride).saturating_add(x0 + width) > px.len() {
        return false;
    }

    let contiguous = x0 == 0 && width == stride;
    seam.resize(seam_total, 0);
    // Step 1: back up the `tiles - 1` boundary seam strips that adjacent bands would overwrite.
    for s in 0..(tiles - 1) {
        let seam_row = if dy < 0 {
            dst_y0 + (s + 1) * band
        } else {
            dst_y0 + (s + 1) * band - shift
        };
        let dst = &mut seam[s * seam_per..(s + 1) * seam_per];
        if contiguous {
            let start = seam_row * stride;
            dst.copy_from_slice(&px[start..start + seam_per]);
        } else {
            for r in 0..shift {
                let start = (seam_row + r) * stride + x0;
                dst[r * width..(r + 1) * width].copy_from_slice(&px[start..start + width]);
            }
        }
    }

    struct Base(*mut u32);
    // SAFETY: each worker operates on a disjoint row range (plus read-only `seam` and read-only
    // head/tail source rows outside `[dst_y0, dst_y1)`).
    unsafe impl Sync for Base {}
    impl Base {
        fn at(&self, offset: usize) -> *mut u32 {
            self.0.wrapping_add(offset)
        }
    }

    let base = Base(px.as_mut_ptr());
    let seam_ref: &[u32] = seam;
    let _ = src_y0;
    run(tiles, &|t| {
        let r0 = t * band;
        let r1 = ((t + 1) * band).min(rows);
        let len = r1 - r0;
        let y0 = dst_y0 + r0;
        let y1 = dst_y0 + r1;
        if dy < 0 {
            if t + 1 < tiles {
                let main = len - shift;
                if contiguous {
                    // SAFETY: `[y0, y1)` is owned exclusively by worker `t`, and `main + shift == len`.
                    unsafe {
                        std::ptr::copy(
                            base.at((y0 + shift) * stride),
                            base.at(y0 * stride),
                            main * stride,
                        );
                        std::ptr::copy_nonoverlapping(
                            seam_ref.as_ptr().add(t * seam_per),
                            base.at((y0 + main) * stride),
                            seam_per,
                        );
                    }
                } else {
                    for r in 0..main {
                        // SAFETY: disjoint row range `[y0, y1)` owned exclusively by worker `t`.
                        unsafe {
                            std::ptr::copy_nonoverlapping(
                                base.at((y0 + r + shift) * stride + x0),
                                base.at((y0 + r) * stride + x0),
                                width,
                            );
                        }
                    }
                    let s = &seam_ref[t * seam_per..(t + 1) * seam_per];
                    for r in 0..shift {
                        // SAFETY: disjoint row range `[y0, y1)` owned exclusively by worker `t`.
                        unsafe {
                            std::ptr::copy_nonoverlapping(
                                s.as_ptr().add(r * width),
                                base.at((y0 + main + r) * stride + x0),
                                width,
                            );
                        }
                    }
                }
            } else if contiguous {
                // SAFETY: last band owns `[y0, dst_y1)` and reads read-only tail `[dst_y1, dst_y1 + shift)`.
                unsafe {
                    std::ptr::copy(
                        base.at((y0 + shift) * stride),
                        base.at(y0 * stride),
                        len * stride,
                    );
                }
            } else {
                for r in 0..len {
                    // SAFETY: last band owns `[y0, dst_y1)` and reads read-only tail `[dst_y1, dst_y1 + shift)`.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            base.at((y0 + r + shift) * stride + x0),
                            base.at((y0 + r) * stride + x0),
                            width,
                        );
                    }
                }
            }
        } else if t > 0 {
            let main = len - shift;
            if contiguous {
                // SAFETY: `[y0, y1)` is owned exclusively by worker `t`, and `main + shift == len`.
                unsafe {
                    std::ptr::copy(
                        base.at(y0 * stride),
                        base.at((y0 + shift) * stride),
                        main * stride,
                    );
                    std::ptr::copy_nonoverlapping(
                        seam_ref.as_ptr().add((t - 1) * seam_per),
                        base.at(y0 * stride),
                        seam_per,
                    );
                }
            } else {
                for r in (0..main).rev() {
                    // SAFETY: disjoint row range `[y0, y1)` owned exclusively by worker `t`.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            base.at((y0 + r) * stride + x0),
                            base.at((y0 + r + shift) * stride + x0),
                            width,
                        );
                    }
                }
                let s = &seam_ref[(t - 1) * seam_per..t * seam_per];
                for r in 0..shift {
                    // SAFETY: disjoint row range `[y0, y1)` owned exclusively by worker `t`.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            s.as_ptr().add(r * width),
                            base.at((y0 + r) * stride + x0),
                            width,
                        );
                    }
                }
            }
        } else if contiguous {
            // SAFETY: band 0 owns `[dst_y0, y1)` and reads read-only head `[dst_y0 - shift, dst_y0)`.
            unsafe {
                std::ptr::copy(
                    base.at((y0 - shift) * stride),
                    base.at(y0 * stride),
                    len * stride,
                );
            }
        } else {
            for r in (0..len).rev() {
                // SAFETY: band 0 owns `[dst_y0, y1)` and reads read-only head `[dst_y0 - shift, dst_y0)`.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        base.at((y0 + r - shift) * stride + x0),
                        base.at((y0 + r) * stride + x0),
                        width,
                    );
                }
            }
        }
        let _ = y1;
    });
    true
}

#[cfg(test)]
mod tests;
