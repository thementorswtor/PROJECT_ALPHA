//! Host-memory admission for speculative texture work and reusable upload storage.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
static PRESSURED: AtomicBool = AtomicBool::new(false);
static HEADROOM: AtomicU64 = AtomicU64::new(u64::MAX);

fn memory_status() -> Option<MEMORYSTATUSEX> {
    // SAFETY: the API initializes the fields of a correctly sized structure.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

// The texture sweep may run for seconds inside a single submitted frame.
static NEXT_COMMIT_SAMPLE: AtomicU64 = AtomicU64::new(0);
static AVAILABLE_COMMIT: AtomicU64 = AtomicU64::new(u64::MAX);
static RETRY_UPLOAD_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn allocation_error(error: &windows::core::Error) {
    if error.code() == windows::Win32::Foundation::E_OUTOFMEMORY {
        RETRY_UPLOAD_AT.fetch_max(crate::host::coarse_ms().saturating_add(500), Ordering::Relaxed);
    }
}

thread_local! {
    static STAGING_DEFERRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn note_staging_deferred() {
    STAGING_DEFERRED.set(true);
}

pub(crate) fn take_staging_deferred() -> bool {
    STAGING_DEFERRED.replace(false)
}

pub(crate) fn upload_refused() -> bool {
    crate::host::coarse_ms() < RETRY_UPLOAD_AT.load(Ordering::Relaxed)
}

fn sample_commit(now: u64) -> u64 {
    let next = NEXT_COMMIT_SAMPLE.load(Ordering::Relaxed);
    if now >= next
        && NEXT_COMMIT_SAMPLE
            .compare_exchange(next, now.saturating_add(32), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        && let Some(status) = memory_status()
    {
        AVAILABLE_COMMIT.store(status.ullAvailPageFile, Ordering::Relaxed);
    }
    AVAILABLE_COMMIT.load(Ordering::Relaxed)
}

fn has_upload_reserve(commit: u64, bake: bool) -> bool {
    // Keep a protective floor against Rust/game OOM aborts without starving
    // bindless world textures or one-shot ped decoration bakes when steady-state
    // commit headroom sits in the 1-4 GiB range on 32 GiB hosts.
    commit >= if bake { 256 * MIB } else { 512 * MIB }
}

fn has_growth_reserve(commit: u64, bake: bool) -> bool {
    // Growing a fresh 64 MiB upload block for speculative bindless prefetch
    // requires more headroom than reusing slices already committed inside the
    // staging pool.
    commit >= if bake { 256 * MIB } else { 1024 * MIB }
}

/// Leave commit for game allocations and submissions already in flight while
/// still letting bindless textures and one-shot material bakes upload.
pub(crate) fn admit_texture_pass(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_upload_reserve(sample_commit(now), bake)
}

/// Whether the staging allocator may commit a brand-new OS upload buffer
/// (reusing existing free ranges in already-committed pool blocks stays open
/// whenever `admit_texture_pass` is true).
pub(crate) fn allow_staging_growth(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_growth_reserve(sample_commit(now), bake)
}

/// The PC's physical memory in bytes, if the system says.
pub(crate) fn total_ram() -> Option<u64> {
    static TOTAL: OnceLock<Option<u64>> = OnceLock::new();
    *TOTAL.get_or_init(|| memory_status().map(|s| s.ullTotalPhys))
}

pub(crate) fn limited_host_ram() -> bool {
    static LIMITED: OnceLock<bool> = OnceLock::new();
    *LIMITED.get_or_init(|| memory_status().is_some_and(|s| s.ullTotalPhys <= 32 * GIB))
}

fn next_pressure(was: bool, physical: u64, commit: u64) -> bool {
    if was {
        physical < 5 * GIB || commit < 6 * GIB
    } else {
        physical <= 3 * GIB || commit <= 4 * GIB
    }
}

/// The card's share of the PC's memory: its budget and what is in use, if
/// the system says and `VICTORY_SHARED_PRESSURE` is not 0.
fn shared_use() -> Option<(u64, u64)> {
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("VICTORY_SHARED_PRESSURE").is_none_or(|v| v != "0")) {
        return None;
    }
    let [_, _, budget, used] = crate::host::host()?.video_memory()?;
    (budget > 0).then_some((budget, used))
}

/// What calls for an emergency reclaim (`crate::host::maybe_emergency_reclaim`)
/// before a host list or prelude is made. After crossducking/RAZDA4A-XEN
/// 7e9c3b9 (`classify_pressure`: free commit under 2.5 GiB or shared GPU use
/// at 88 %) and ScarlettPort. On a 16 GB PC (RTX 4060, 64 GB page file)
/// commit never ran out: runs ended with E_OUTOFMEMORY making or closing host
/// lists with the card's share of the PC's memory near its budget and
/// physical memory nearly all taken, since lists and shared GPU memory need
/// locked RAM. So the card's share and free physical memory come first;
/// commit stays as a last line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Emergency {
    SharedGpu = 1,
    PhysicalRam = 2,
    Commit = 3,
}

impl Emergency {
    pub(crate) fn why(self) -> &'static str {
        match self {
            Emergency::SharedGpu => "shared GPU memory at 88 % of its budget",
            Emergency::PhysicalRam => "free physical memory under 512 MiB",
            Emergency::Commit => "free commit under 2.5 GiB",
        }
    }

    fn from_code(code: u8) -> Option<Emergency> {
        match code {
            1 => Some(Emergency::SharedGpu),
            2 => Some(Emergency::PhysicalRam),
            3 => Some(Emergency::Commit),
            _ => None,
        }
    }
}

/// Shared GPU use (percent of its budget), free physical memory and free
/// commit at which [`emergency`] says so.
const EMERGENCY_SHARED_PERCENT: u64 = 88;
const EMERGENCY_PHYSICAL: u64 = 512 * MIB;
const EMERGENCY_COMMIT: u64 = 2560 * MIB;

/// [`emergency`]'s decision: `shared` is the card's share's (budget, use).
fn emergency_for(physical: u64, commit: u64, shared: Option<(u64, u64)>) -> Option<Emergency> {
    if shared.is_some_and(|(budget, used)| {
        budget > 0 && u128::from(used) * 100 >= u128::from(budget) * u128::from(EMERGENCY_SHARED_PERCENT)
    }) {
        Some(Emergency::SharedGpu)
    } else if physical < EMERGENCY_PHYSICAL {
        Some(Emergency::PhysicalRam)
    } else if commit < EMERGENCY_COMMIT {
        Some(Emergency::Commit)
    } else {
        None
    }
}

/// [`emergency`]'s and [`pipeline_pressure`]'s last answers (0: none) and
/// when they are asked again.
static EMERGENCY_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static PIPELINE_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static NEXT_EMERGENCY_SAMPLE: AtomicU64 = AtomicU64::new(0);

/// Samples the PC's memory for [`emergency`] and [`pipeline_pressure`], at
/// most every 50 ms, as host lists and pipelines are made on many threads.
fn sample_emergency() {
    let now = crate::host::coarse_ms();
    let next = NEXT_EMERGENCY_SAMPLE.load(Ordering::Relaxed);
    if now >= next
        && NEXT_EMERGENCY_SAMPLE
            .compare_exchange(next, now.saturating_add(50), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        && let Some(status) = memory_status()
    {
        let shared = shared_use();
        let found = emergency_for(status.ullAvailPhys, status.ullAvailPageFile, shared);
        EMERGENCY_STATE.store(found.map_or(0, |e| e as u8), Ordering::Relaxed);
        let pipelines = pipeline_pressure_for(status.ullAvailPhys, shared, critical_commit());
        PIPELINE_STATE.store(pipelines.map_or(0, |p| p as u8), Ordering::Relaxed);
    }
}

/// Whether memory is short enough for an emergency reclaim, and why
/// ([`emergency_for`]).
pub(crate) fn emergency() -> Option<Emergency> {
    sample_emergency();
    Emergency::from_code(EMERGENCY_STATE.load(Ordering::Relaxed))
}

/// Why host pipelines are made one at a time (`crate::pipeline::make`'s RAM
/// gate): the driver's compiles take memory of their own, and on a 16 GB PC
/// (RTX 4060, 2026-11-28) the NVIDIA driver faulted inside pipeline creation
/// with 275 MB of physical memory free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PipelinePressure {
    SharedGpu = 1,
    PhysicalRam = 2,
    Commit = 3,
}

/// Shared GPU use (percent of its budget) and free physical memory under
/// which [`pipeline_pressure`] says so.
const PIPELINE_SHARED_PERCENT: u64 = 92;
const PIPELINE_PHYSICAL: u64 = 768 * MIB;

/// [`pipeline_pressure`]'s decision: `shared` is the card's share's (budget,
/// use), `critical` [`critical_commit`].
fn pipeline_pressure_for(physical: u64, shared: Option<(u64, u64)>, critical: bool) -> Option<PipelinePressure> {
    if shared.is_some_and(|(budget, used)| {
        budget > 0 && u128::from(used) * 100 >= u128::from(budget) * u128::from(PIPELINE_SHARED_PERCENT)
    }) {
        Some(PipelinePressure::SharedGpu)
    } else if physical < PIPELINE_PHYSICAL {
        Some(PipelinePressure::PhysicalRam)
    } else if critical {
        Some(PipelinePressure::Commit)
    } else {
        None
    }
}

/// Whether memory is short enough that host pipelines are made one at a
/// time, and why: the card's share of the PC's memory at 92 % of its
/// budget, free physical memory under 768 MiB, or commit critical
/// ([`critical_commit`]).
pub(crate) fn pipeline_pressure() -> Option<&'static str> {
    sample_emergency();
    match PIPELINE_STATE.load(Ordering::Relaxed) {
        1 => Some("shared GPU memory at 92 % of its budget"),
        2 => Some("free physical memory under 768 MiB"),
        3 => Some("free commit under 1.5 GiB or an allocation just failed"),
        _ => None,
    }
}

/// Whether an emergency reclaim may run at `now` (milliseconds), the last
/// having run at `last`: a forced one (after E_OUTOFMEMORY) 100 ms after the
/// last, one ahead of need `rest` ms after it ([`next_reclaim_rest`]: 1 s,
/// longer while it keeps finding little), so that lists and preludes let go
/// are not made again and let go once more frame after frame. (RAZDA4A-XEN
/// 7e9c3b9 waits 100 and 250 ms.)
pub(crate) fn reclaim_due(now: u64, last: Option<u64>, forced: bool, rest: u64) -> bool {
    let rest = if forced { 100 } else { rest };
    last.is_none_or(|last| now.saturating_sub(last) >= rest)
}

/// The rest between emergency reclaims ahead of need: at first, the most,
/// and what a reclaim must let go (estimated) not to lengthen it.
pub(crate) const RECLAIM_REST_FIRST: u64 = 1000;
pub(crate) const RECLAIM_REST_MOST: u64 = 30_000;
pub(crate) const RECLAIM_WORTH: u64 = 64 * MIB;

/// The rest before the next emergency reclaim ahead of need, after one that
/// let go about `freed` bytes, the rest before it having been `rest`:
/// doubled (up to [`RECLAIM_REST_MOST`]) when it let go under
/// [`RECLAIM_WORTH`] or what the last one let go was made again since
/// (`refilled`), else [`RECLAIM_REST_FIRST`]. The card's share of the PC's
/// memory stays at 88 % for minutes while the title's textures overflow the
/// card's memory (play-vn-20261128-161158: 95 reclaims in 7.5 minutes, every
/// 1.3 s, each letting go of up to 301 idle lists the next frames made
/// again). Back to [`RECLAIM_REST_FIRST`] once memory is no longer short
/// (`crate::host::maybe_emergency_reclaim`).
pub(crate) fn next_reclaim_rest(rest: u64, freed: u64, refilled: bool) -> u64 {
    if freed < RECLAIM_WORTH || refilled {
        rest.saturating_mul(2).clamp(RECLAIM_REST_FIRST, RECLAIM_REST_MOST)
    } else {
        RECLAIM_REST_FIRST
    }
}

/// How long memory must not be short before reclaims ahead of need start
/// again from [`RECLAIM_REST_FIRST`]: the card's share hovering at 88 % goes
/// under it for a sample now and then.
pub(crate) const RECLAIM_CALM_MS: u64 = 5000;

/// The rest before the next reclaim ahead of need, `rest` so far, when
/// memory has not been short for `clear_ms`.
pub(crate) fn calm_reclaim_rest(rest: u64, clear_ms: u64) -> u64 {
    if clear_ms >= RECLAIM_CALM_MS { RECLAIM_REST_FIRST } else { rest }
}

/// Called by the once-per-second submission sweep. A failed sample keeps the last good state.
pub(crate) fn refresh() {
    let Some(status) = memory_status() else { return };
    let (physical, commit) = (status.ullAvailPhys, status.ullAvailPageFile);
    HEADROOM.store(physical.min(commit), Ordering::Relaxed);
    let was = pressured();
    let pressure = next_pressure(was, physical, commit);
    if pressure != was {
        PRESSURED.store(pressure, Ordering::Relaxed);
        if pressure {
            tracing::warn!(
                pid = std::process::id(),
                frame = crate::frame::current(),
                physical_free_mib = physical >> 20,
                available_commit_mib = commit >> 20,
                buffer_mirror_span_mib = crate::shadow::live_span_bytes() >> 20,
                texture_staging_mib = crate::texture::live_staging_bytes() >> 20,
                spare_scratch_mib = crate::host::ALIVE[4].load(Ordering::Relaxed) >> 20,
                game_filled_gpu_texture_mib = crate::resource::KINDS[1].load(Ordering::Relaxed) >> 20,
                "host memory pressure: limiting texture prefetch and idle upload storage"
            );
        } else {
            tracing::info!(physical_free_mib = physical >> 20, available_commit_mib = commit >> 20, "host memory pressure cleared");
        }
    }
}

pub(crate) fn headroom() -> Option<u64> {
    let bytes = HEADROOM.load(Ordering::Relaxed);
    (bytes != u64::MAX).then_some(bytes)
}

pub(crate) fn pressured() -> bool {
    PRESSURED.load(Ordering::Relaxed)
}

/// True when OS commit headroom is critically low (< 1.5 GiB) or an allocation
/// just failed with `E_OUTOFMEMORY`, requiring emergency throttling.
pub(crate) fn critical_commit() -> bool {
    let now = crate::host::coarse_ms();
    now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) || sample_commit(now) < 1536 * MIB
}

/// A soft per-frame admission limit. A single texture can cross it. The
/// queue retains unserved slots so they can be retried on later frames.
pub(crate) fn prefetch_limit(bytes: u64, pressure: bool, critical: bool, limited: bool, staging: u64) -> u64 {
    if critical {
        bytes.min(16 << 20)
    } else if pressure || (limited && staging >= GIB) {
        bytes.min(64 << 20)
    } else {
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bake_and_lookahead_leave_room_for_live_game_allocations() {
        for (commit, bake, lookahead, growth) in [
            (128 * MIB, false, false, false),
            (256 * MIB, true, false, false),
            (512 * MIB, true, true, false),
            (768 * MIB, true, true, false),
            (1024 * MIB, true, true, true),
        ] {
            assert_eq!(has_upload_reserve(commit, true), bake);
            assert_eq!(has_upload_reserve(commit, false), lookahead);
            assert_eq!(has_growth_reserve(commit, false), growth);
        }
    }

    #[test]
    fn either_constraint_enters_pressure_and_both_must_recover() {
        assert!(next_pressure(false, 12 * GIB, 4 * GIB));
        assert!(next_pressure(false, 3 * GIB, 16 * GIB));
        assert!(next_pressure(true, 4 * GIB, 7 * GIB));
        assert!(next_pressure(true, 6 * GIB, 5 * GIB));
        assert!(!next_pressure(true, 5 * GIB, 6 * GIB));
        assert!(!next_pressure(false, 4 * GIB, 5 * GIB));
    }

    #[test]
    fn emergency_comes_from_shared_gpu_use_then_physical_then_commit() {
        let plenty = (8 * GIB, 16 * GIB);
        assert_eq!(emergency_for(plenty.0, plenty.1, None), None);
        assert_eq!(emergency_for(plenty.0, plenty.1, Some((100, 87))), None);
        assert_eq!(emergency_for(plenty.0, plenty.1, Some((100, 88))), Some(Emergency::SharedGpu));
        // The RTX 4060 PC: 5.8 GB of a 7.4 GB budget is 78 %, 6.6 GB is 89 %.
        assert_eq!(emergency_for(plenty.0, plenty.1, Some((7400 * MIB, 5800 * MIB))), None);
        assert_eq!(emergency_for(plenty.0, plenty.1, Some((7400 * MIB, 6600 * MIB))), Some(Emergency::SharedGpu));
        // A budget the system does not give is no emergency.
        assert_eq!(emergency_for(plenty.0, plenty.1, Some((0, 5 * GIB))), None);
        assert_eq!(emergency_for(511 * MIB, plenty.1, Some((100, 50))), Some(Emergency::PhysicalRam));
        assert_eq!(emergency_for(512 * MIB, plenty.1, Some((100, 50))), None);
        assert_eq!(emergency_for(plenty.0, 2559 * MIB, None), Some(Emergency::Commit));
        assert_eq!(emergency_for(plenty.0, 2560 * MIB, None), None);
        // Shared GPU use is named first when several hold.
        assert_eq!(emergency_for(100 * MIB, 100 * MIB, Some((100, 99))), Some(Emergency::SharedGpu));
        assert_eq!(emergency_for(100 * MIB, 100 * MIB, None), Some(Emergency::PhysicalRam));
        for e in [Emergency::SharedGpu, Emergency::PhysicalRam, Emergency::Commit] {
            assert_eq!(Emergency::from_code(e as u8), Some(e));
        }
        assert_eq!(Emergency::from_code(0), None);
    }

    #[test]
    fn pipelines_go_one_at_a_time_from_92_percent_shared_or_768_mib_free() {
        let plenty = 8 * GIB;
        assert_eq!(pipeline_pressure_for(plenty, None, false), None);
        assert_eq!(pipeline_pressure_for(plenty, Some((100, 91)), false), None);
        assert_eq!(pipeline_pressure_for(plenty, Some((100, 92)), false), Some(PipelinePressure::SharedGpu));
        assert_eq!(pipeline_pressure_for(plenty, Some((0, 5 * GIB)), false), None);
        assert_eq!(pipeline_pressure_for(767 * MIB, None, false), Some(PipelinePressure::PhysicalRam));
        assert_eq!(pipeline_pressure_for(768 * MIB, None, false), None);
        // The crash: 275 MB free.
        assert_eq!(pipeline_pressure_for(275 * MIB, Some((100, 50)), false), Some(PipelinePressure::PhysicalRam));
        assert_eq!(pipeline_pressure_for(plenty, None, true), Some(PipelinePressure::Commit));
        assert_eq!(pipeline_pressure_for(100 * MIB, Some((100, 99)), true), Some(PipelinePressure::SharedGpu));
    }

    #[test]
    fn emergency_reclaims_rest_100_ms_forced_and_1_s_ahead_of_need() {
        let first = RECLAIM_REST_FIRST;
        assert!(reclaim_due(0, None, false, first));
        assert!(reclaim_due(0, None, true, first));
        assert!(!reclaim_due(1099, Some(1000), true, first));
        assert!(reclaim_due(1100, Some(1000), true, first));
        assert!(!reclaim_due(1999, Some(1000), false, first));
        assert!(reclaim_due(2000, Some(1000), false, first));
        // A clock behind the last one (another thread's sample) waits.
        assert!(!reclaim_due(900, Some(1000), true, first));
        // A longer rest ahead of need; a forced one keeps its 100 ms.
        assert!(!reclaim_due(8999, Some(1000), false, 8000));
        assert!(reclaim_due(9000, Some(1000), false, 8000));
        assert!(reclaim_due(1100, Some(1000), true, RECLAIM_REST_MOST));
    }

    #[test]
    fn emergency_reclaims_ahead_of_need_back_off_while_they_find_little() {
        let worth = RECLAIM_WORTH;
        // Little let go: 1 s, 2, 4, 8, 16, then 30 s and no further.
        let mut rest = RECLAIM_REST_FIRST;
        let mut seen = Vec::new();
        for _ in 0..7 {
            rest = next_reclaim_rest(rest, worth - 1, false);
            seen.push(rest);
        }
        assert_eq!(seen, [2000, 4000, 8000, 16_000, 30_000, 30_000, 30_000]);
        // Much let go, but made again since the last: backs off as well.
        assert_eq!(next_reclaim_rest(4000, 10 * worth, true), 8000);
        // Much let go and not made again: every second again.
        assert_eq!(next_reclaim_rest(16_000, worth, false), RECLAIM_REST_FIRST);
        // A rest out of range comes back into it.
        assert_eq!(next_reclaim_rest(0, 0, false), RECLAIM_REST_FIRST);
        assert_eq!(next_reclaim_rest(u64::MAX, 0, true), RECLAIM_REST_MOST);
        // Memory short no longer: back to 1 s only after 5 s of that.
        assert_eq!(calm_reclaim_rest(16_000, RECLAIM_CALM_MS - 1), 16_000);
        assert_eq!(calm_reclaim_rest(16_000, RECLAIM_CALM_MS), RECLAIM_REST_FIRST);
    }

    #[test]
    fn prefetch_respects_existing_budgets_and_resumes_after_recovery() {
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB - 1), 512 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, false, 2 * GIB), 512 << 20);
        assert_eq!(prefetch_limit(0, true, true, false, 0), 0);
        assert_eq!(prefetch_limit(8 << 20, true, true, false, 0), 8 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, false, 0), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, true, false, 0), 16 << 20);
        assert_eq!(prefetch_limit(192 << 20, false, false, false, 0), 192 << 20);
    }
}
