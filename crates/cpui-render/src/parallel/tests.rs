use super::*;

#[test]
fn bands_cover_every_row_exactly_once() {
    let (stride, rows) = (1 << 11, 2000);
    let mut px = vec![0u32; stride * rows + 7];
    let work = px.len();
    bands(&mut px, stride, 4, work, |first, band| {
        for (i, line) in band.chunks_mut(stride).enumerate() {
            for p in line {
                *p += (first + i) as u32 + 1;
            }
        }
    });
    for (y, line) in px.chunks(stride).enumerate() {
        assert!(line.iter().all(|&p| p == y as u32 + 1), "row {y}");
    }
}

#[test]
fn small_buffers_run_on_the_caller() {
    let caller = std::thread::current().id();
    let mut px = vec![0u32; 4096];
    bands(&mut px, 64, 4, 4096, |first, band| {
        assert_eq!((first, band.len()), (0, 4096));
        assert_eq!(std::thread::current().id(), caller);
    });
}

#[test]
fn concurrent_callers_all_finish() {
    let total = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..50 {
                    run(8, &|_| {
                        total.fetch_add(1, Ordering::Relaxed);
                    });
                }
            });
        }
    });
    assert_eq!(total.load(Ordering::Relaxed), 4 * 50 * 8);
}

/// A panic in any band reaches the submitter, and later jobs still complete.
#[test]
fn a_panic_in_any_band_reaches_the_caller() {
    use std::sync::atomic::AtomicUsize;
    for failing in 0..4 {
        let result = std::panic::catch_unwind(|| {
            run(4, &|index| {
                // Let every thread claim, so the failing band is not always the caller's.
                std::thread::sleep(std::time::Duration::from_millis(5));
                assert_ne!(index, failing, "band {failing} fails");
            });
        });
        assert!(
            result.is_err(),
            "the panic in band {failing} did not reach the caller"
        );
    }
    let done = AtomicUsize::new(0);
    run(8, &|_| {
        done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(done.into_inner(), 8);
}

#[test]
fn scroll_vertical_matches_serial_copy_with_padded_stride() {
    let (width, height, stride) = (2003usize, 1400usize, 2016usize);
    let mut initial = vec![0u32; stride * height];
    for y in 0..height {
        for x in 0..stride {
            initial[y * stride + x] = ((y as u32) << 16) | (x as u32);
        }
    }
    let mut seam = Vec::new();
    for (x0, w, y0, y1, dy) in [
        (0, stride, 40, height - 37, -37),
        (0, stride, 77, height, 37),
        (0, width, 40, height - 37, -37),
        (0, width, 77, height, 37),
        (17, width - 51, 100, height - 120, -25),
        (17, width - 51, 125, height - 95, 25),
    ] {
        let mut got = initial.clone();
        assert!(scroll_vertical(
            &mut got, stride, 4, x0, w, y0, y1, dy, &mut seam
        ));
        let mut want = initial.clone();
        if dy < 0 {
            for y in y0..y1 {
                let src = (y as isize - dy as isize) as usize;
                want.copy_within(src * stride + x0..src * stride + x0 + w, y * stride + x0);
            }
        } else {
            for y in (y0..y1).rev() {
                let src = (y as isize - dy as isize) as usize;
                want.copy_within(src * stride + x0..src * stride + x0 + w, y * stride + x0);
            }
        }
        assert_eq!(got, want, "mismatch for ({x0}, {w}, {y0}, {y1}, {dy})");
    }
}
