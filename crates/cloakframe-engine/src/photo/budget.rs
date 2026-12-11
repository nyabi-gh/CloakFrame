use std::fmt;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::cancel::CancelToken;

/// How a decoded image stores one pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelLayout {
    pub bytes: u64,
    pub channels: u64,
}

/// Working memory one image is expected to need, per pixel: the decoded image and one working
/// copy of it (a color conversion, or the mask's copy of its region), the blur's f32 window
/// (4 bytes a channel), and 4 bytes for the detection copy and encoder state; plus the encoded
/// bytes held while it is processed. Measured through the whole processor in
/// tests/allocations.rs; 1.12.1's flat 16 bytes a pixel fell short for blur and 16-bit images.
pub fn estimated_bytes(pixels: u64, encoded: u64, layout: PixelLayout) -> u64 {
    let per_pixel = 2 * layout.bytes + 4 * layout.channels + 4;
    pixels.saturating_mul(per_pixel).saturating_add(encoded)
}

/// The custom mask's premultiplied crop stores four f32 samples per overlay pixel.
pub fn overlay_working_bytes(width: u32, height: u32) -> u64 {
    u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(16)
}

/// Shared limit on the memory images in flight may use, so parallel items cannot together exhaust
/// RAM. An image that alone exceeds the limit is refused; others wait for room.
#[derive(Debug, Clone)]
pub struct MemoryBudget(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    capacity: u64,
    state: Mutex<State>,
    freed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    used: u64,
    reading: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetError {
    TooLarge { needed: u64, capacity: u64 },
    Cancelled,
}

impl fmt::Display for BudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { needed, capacity } => write!(
                f,
                "the image needs about {} MiB, more than the {} MiB this computer allows for one image",
                needed >> 20,
                capacity >> 20
            ),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for BudgetError {}

#[derive(Debug)]
pub struct MemoryPermit {
    budget: MemoryBudget,
    bytes: u64,
}

impl Drop for MemoryPermit {
    fn drop(&mut self) {
        let inner = &self.budget.0;
        inner.state.lock().unwrap_or_else(|e| e.into_inner()).used -= self.bytes;
        inner.freed.notify_all();
    }
}

impl MemoryBudget {
    pub fn new(capacity: u64) -> Self {
        Self(Arc::new(Inner {
            capacity,
            state: Mutex::new(State::default()),
            freed: Condvar::new(),
        }))
    }

    /// A quarter of physical memory, kept between 512 MiB and 16 GiB (1.12.1's rule).
    pub fn for_this_computer() -> Self {
        const MIN: u64 = 512 << 20;
        const MAX: u64 = 16 << 30;
        Self::new(physical_memory().map_or(MIN, |total| (total / 4).clamp(MIN, MAX)))
    }

    pub fn capacity(&self) -> u64 {
        self.0.capacity
    }

    pub fn acquire(&self, bytes: u64, cancel: &CancelToken) -> Result<MemoryPermit, BudgetError> {
        let inner = &self.0;
        if bytes > inner.capacity {
            return Err(BudgetError::TooLarge {
                needed: bytes,
                capacity: inner.capacity,
            });
        }
        let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        while bytes > inner.capacity - state.used {
            if cancel.is_cancelled() {
                return Err(BudgetError::Cancelled);
            }
            state = inner
                .freed
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        state.used += bytes;
        Ok(MemoryPermit {
            budget: self.clone(),
            bytes,
        })
    }

    /// Only one encoded source can wait to upgrade, so readers cannot block each other's upgrades.
    pub fn acquire_for_read(
        &self,
        bytes: u64,
        cancel: &CancelToken,
    ) -> Result<ReadPermit, BudgetError> {
        let inner = &self.0;
        if bytes > inner.capacity {
            return Err(BudgetError::TooLarge {
                needed: bytes,
                capacity: inner.capacity,
            });
        }
        let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if cancel.is_cancelled() {
                return Err(BudgetError::Cancelled);
            }
            if !state.reading && bytes <= inner.capacity - state.used {
                break;
            }
            state = inner
                .freed
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        state.reading = true;
        state.used += bytes;
        Ok(ReadPermit {
            budget: self.clone(),
            bytes,
            active: true,
        })
    }
}

#[derive(Debug)]
pub struct ReadPermit {
    budget: MemoryBudget,
    bytes: u64,
    active: bool,
}

impl ReadPermit {
    pub fn upgrade(
        mut self,
        total: u64,
        cancel: &CancelToken,
    ) -> Result<MemoryPermit, BudgetError> {
        let inner = &self.budget.0;
        if total > inner.capacity {
            return Err(BudgetError::TooLarge {
                needed: total,
                capacity: inner.capacity,
            });
        }
        let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if cancel.is_cancelled() {
                return Err(BudgetError::Cancelled);
            }
            if total <= inner.capacity - (state.used - self.bytes) {
                break;
            }
            state = inner
                .freed
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        state.used = state.used - self.bytes + total;
        state.reading = false;
        self.active = false;
        inner.freed.notify_all();
        Ok(MemoryPermit {
            budget: self.budget.clone(),
            bytes: total,
        })
    }
}

impl Drop for ReadPermit {
    fn drop(&mut self) {
        if self.active {
            let inner = &self.budget.0;
            let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.reading = false;
            state.used -= self.bytes;
            inner.freed.notify_all();
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn physical_memory() -> Option<u64> {
    let mut bytes: u64 = 0;
    let mut size = size_of::<u64>();
    // SAFETY: hw.memsize is a u64; `bytes` and `size` describe a buffer of exactly that size.
    let ok = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut bytes).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (ok == 0 && bytes > 0).then_some(bytes)
}

#[cfg(all(unix, not(target_os = "macos")))]
#[allow(unsafe_code)]
fn physical_memory() -> Option<u64> {
    // SAFETY: sysconf only reads the two configuration values.
    let (pages, page_size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGE_SIZE),
        )
    };
    let pages = u64::try_from(pages).ok().filter(|&p| p > 0)?;
    pages.checked_mul(u64::try_from(page_size).ok().filter(|&s| s > 0)?)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn physical_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: MEMORYSTATUSEX is plain data; dwLength must be set before the call fills it in.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut status) != 0 && status.ullTotalPhys > 0)
            .then_some(status.ullTotalPhys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_like_1121_and_saturates() {
        let rgb8 = PixelLayout {
            bytes: 3,
            channels: 3,
        };
        assert_eq!(estimated_bytes(4, 100, rgb8), 4 * 22 + 100);
        assert_eq!(estimated_bytes(u64::MAX, 1, rgb8), u64::MAX);
        assert_eq!(estimated_bytes(u64::MAX, u64::MAX, rgb8), u64::MAX);
        assert_eq!(overlay_working_bytes(3, 4), 192);
        assert_eq!(overlay_working_bytes(u32::MAX, u32::MAX), u64::MAX);
    }

    #[test]
    fn the_computer_budget_is_a_clamped_quarter_of_ram() {
        let total = physical_memory().expect("the test machine reports its memory");
        let budget = MemoryBudget::for_this_computer().capacity();
        assert_eq!(budget, (total / 4).clamp(512 << 20, 16 << 30));
    }

    #[test]
    fn refuses_what_can_never_fit_and_waits_for_room_otherwise() {
        let budget = MemoryBudget::new(100);
        let cancel = CancelToken::new();
        assert_eq!(
            budget.acquire(101, &cancel).unwrap_err(),
            BudgetError::TooLarge {
                needed: 101,
                capacity: 100
            }
        );
        let first = budget.acquire(70, &cancel).unwrap();
        std::thread::scope(|s| {
            let waiter = s.spawn(|| budget.acquire(60, &cancel).map(|_| ()));
            std::thread::sleep(Duration::from_millis(30));
            assert!(!waiter.is_finished());
            drop(first);
            waiter.join().unwrap().unwrap();
        });
    }

    #[test]
    fn a_waiting_acquire_stops_when_cancelled() {
        let budget = MemoryBudget::new(100);
        let _held = budget.acquire(100, &CancelToken::new()).unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert_eq!(
            budget.acquire(1, &cancel).unwrap_err(),
            BudgetError::Cancelled
        );
    }

    #[test]
    fn concurrent_read_upgrades_stay_within_budget() {
        let budget = MemoryBudget::new(100);
        let cancel = CancelToken::new();
        let start = Arc::new(std::sync::Barrier::new(8));
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let start = start.clone();
                let done = done.clone();
                let budget = &budget;
                let cancel = &cancel;
                scope.spawn(move || {
                    start.wait();
                    let work = || -> Result<(), BudgetError> {
                        for _ in 0..100 {
                            let read = budget.acquire_for_read(25, cancel)?;
                            std::thread::yield_now();
                            let permit = read.upgrade(80, cancel)?;
                            let used = budget.0.state.lock().unwrap().used;
                            assert!((80..=budget.capacity()).contains(&used));
                            std::thread::yield_now();
                            drop(permit);
                        }
                        Ok(())
                    };
                    done.send(work()).unwrap();
                });
            }
            for _ in 0..8 {
                let result = finished.recv_timeout(Duration::from_secs(5));
                if result.is_err() {
                    cancel.cancel();
                }
                result.unwrap().unwrap();
            }
        });
        let state = budget.0.state.lock().unwrap();
        assert_eq!(state.used, 0);
        assert!(!state.reading);
    }

    #[test]
    fn refuses_oversized_reads_and_releases_failed_upgrades() {
        let budget = MemoryBudget::new(100);
        let cancel = CancelToken::new();
        let read = budget.acquire_for_read(20, &cancel).unwrap();
        let too_large = BudgetError::TooLarge {
            needed: 101,
            capacity: 100,
        };
        assert_eq!(
            budget.acquire_for_read(101, &cancel).unwrap_err(),
            too_large
        );
        assert_eq!(read.upgrade(101, &cancel).unwrap_err(), too_large);
        let state = budget.0.state.lock().unwrap();
        assert_eq!(state.used, 0);
        assert!(!state.reading);
    }

    #[test]
    fn cancellation_cleans_up_waiting_reads_and_upgrades() {
        let budget = MemoryBudget::new(100);
        let held = budget.acquire(60, &CancelToken::new()).unwrap();
        let read = budget.acquire_for_read(20, &CancelToken::new()).unwrap();
        let cancel_read = CancelToken::new();
        let cancel_upgrade = CancelToken::new();
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| budget.acquire_for_read(10, &cancel_read));
            let upgrade_cancel = &cancel_upgrade;
            let upgrader = scope.spawn(move || read.upgrade(50, upgrade_cancel));
            std::thread::sleep(Duration::from_millis(30));
            let (read_waited, upgrade_waited) = (!reader.is_finished(), !upgrader.is_finished());
            cancel_read.cancel();
            let read_result = reader.join();
            let (used, reading) = {
                let state = budget.0.state.lock().unwrap();
                (state.used, state.reading)
            };
            cancel_upgrade.cancel();
            assert_eq!(
                upgrader.join().unwrap().unwrap_err(),
                BudgetError::Cancelled
            );
            assert_eq!(read_result.unwrap().unwrap_err(), BudgetError::Cancelled);
            assert_eq!((used, reading), (80, true));
            assert!(read_waited && upgrade_waited);
        });
        drop(held);
        let state = budget.0.state.lock().unwrap();
        assert_eq!(state.used, 0);
        assert!(!state.reading);
    }
}
