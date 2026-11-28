//! The card's memory budget, kept actively (`VICTORY_VRAM_BUDGET`, on by
//! default; `=0`: as before, only the texture queue's line of
//! `crate::resource::room`).
//!
//! Once a second (`crate::pool::room`, with the system's numbers) and as
//! soon as the system says the budget changed (its notification event) the
//! budget is read: the card's own memory (`LOCAL`) and the PC's memory
//! shared with the card (`NON_LOCAL`). The textures' share of the card is
//! what the budget less a margin (`VICTORY_VRAM_BUDGET_MARGIN_PCT`, 8) leaves
//! after everything that is not a texture copy (render targets, card copies
//! of title buffers, heaps of our own...). The rest of the crate asks
//! [`pressure`], [`over_budget`] and [`budget_room`].
//!
//! Why: in play-vn-20261128-161158 (RTX 4060, 8 GB, Series S) the card's own
//! use stood at 6.9-7.0 GB of a budget of 6.4-6.8 GB for minutes while the
//! texture queue said "room" (1.4 GB free in half-empty texture blocks was
//! counted as free), the system moved what did not fit into the PC's memory
//! (the shared group at 88 % of its budget all session, 95 emergency
//! reclaims) and the device was removed after 7.5 minutes. What the card
//! does not hold must not be moved there: the textures shrink instead.
//!
//! The shared group above `VICTORY_VRAM_SHARED_PCT` (80) % of its budget
//! counts as the card overflowing: the texture side then shrinks, it does
//! not grow, whatever the card's own use says.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

/// How tight the card's memory is, as the texture side sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Pressure {
    /// Under 90 % of the textures' limit (or no budget kept).
    Room = 0,
    /// Over 90 % of the limit: new large textures leave their top level out.
    Tight = 1,
    /// Over the limit, or the card overflowing into the PC's memory: two
    /// levels out, no new texture blocks, idle copies let go.
    Over = 2,
}

impl Pressure {
    fn from_u8(v: u8) -> Pressure {
        match v {
            2 => Pressure::Over,
            1 => Pressure::Tight,
            _ => Pressure::Room,
        }
    }
}

/// Whether the budget is kept (`VICTORY_VRAM_BUDGET=0`: not).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_VRAM_BUDGET").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            margin_pct = margin_pct(),
            shared_pct = shared_pct(),
            "the card's memory budget is kept actively (VICTORY_VRAM_BUDGET=0: not)"
        );
        on
    })
}

/// The share of the budget kept free of textures, in percent (2 to 30).
fn margin_pct() -> u64 {
    static PCT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *PCT.get_or_init(|| {
        std::env::var("VICTORY_VRAM_BUDGET_MARGIN_PCT")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(8, |p| p.clamp(2, 30))
    })
}

/// The share of the shared group's budget above which the card counts as
/// overflowing, in percent (50 to 98).
fn shared_pct() -> u64 {
    static PCT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *PCT.get_or_init(|| {
        std::env::var("VICTORY_VRAM_SHARED_PCT")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(80, |p| p.clamp(50, 98))
    })
}

/// The bytes of a budget of `budget` the card may hold in all: the budget
/// less `margin_pct` percent of it.
pub(crate) fn limit_of(budget: u64, margin_pct: u64) -> u64 {
    budget.saturating_sub(budget / 100 * margin_pct)
}

/// Whether the shared group is past `pct` percent of its budget.
pub(crate) fn overflowing_of(shared_budget: u64, shared_used: u64, pct: u64) -> bool {
    shared_budget > 0 && u128::from(shared_used) * 100 > u128::from(shared_budget) * u128::from(pct)
}

/// The pressure after `prev` with `used` bytes of the card in use against
/// a limit of `limit` ([`limit_of`]) and the card `overflowing` or not.
/// Over from the limit on (or overflowing), back to tight under 97 % of it;
/// tight from 90 %, back to room under 85 %: a texture made at one level
/// and the next at another, frame after frame, is what this keeps from
/// happening.
pub(crate) fn next_pressure(prev: Pressure, used: u64, limit: u64, overflowing: bool) -> Pressure {
    if limit == 0 {
        return Pressure::Room;
    }
    let at_least = |p: u128| u128::from(used) * 100 >= u128::from(limit) * p;
    let above = |p: u128| u128::from(used) * 100 > u128::from(limit) * p;
    if overflowing || used >= limit || (prev == Pressure::Over && at_least(97)) {
        Pressure::Over
    } else if above(90) || (prev >= Pressure::Tight && at_least(85)) {
        Pressure::Tight
    } else {
        Pressure::Room
    }
}

/// The textures' budget: what `limit` leaves after the card's use that is
/// not texture copies (`used` less `textures`, the bytes texture copies and
/// their blocks hold now).
pub(crate) fn texture_budget_of(limit: u64, used: u64, textures: u64) -> u64 {
    limit.saturating_sub(used.saturating_sub(textures))
}

/// The pressure as of the last reading ([`observe`]), as a number.
static PRESSURE: AtomicU8 = AtomicU8::new(0);
/// Bytes under the limit at the last reading (0 when over it).
static ROOM: AtomicU64 = AtomicU64::new(u64::MAX);
/// The textures' budget at the last reading, and their bytes then.
static TEXTURES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The shared group was past its share at the last reading.
static OVERFLOWING: AtomicBool = AtomicBool::new(false);
/// Readings since the start, and how many of them found the card over.
static READINGS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The pressure as of the last reading; [`Pressure::Room`] with the budget
/// not kept or nothing read yet.
pub(crate) fn pressure() -> Pressure {
    if !on() {
        return Pressure::Room;
    }
    Pressure::from_u8(PRESSURE.load(Relaxed))
}

/// Whether the card is over the textures' limit, or overflowing.
pub(crate) fn over_budget() -> bool {
    pressure() == Pressure::Over
}

/// Whether the shared group was past its share at the last reading.
#[allow(dead_code)] // (asked by the items that follow)
pub(crate) fn overflowing() -> bool {
    on() && OVERFLOWING.load(Relaxed)
}

/// The bytes the card may still take before the limit, as of the last
/// reading (none while the card overflows); `None` with the budget not kept
/// or nothing read yet.
#[allow(dead_code)] // (read by the texture gate; the per-frame upgrade cap that also read it was reverted)
pub(crate) fn budget_room() -> Option<u64> {
    let room = ROOM.load(Relaxed);
    (on() && room != u64::MAX).then_some(room)
}

/// The bytes texture copies and their blocks hold now: copies the title
/// fills, tiles of copies made level by level, and the free part of the
/// texture blocks (it is the card's memory all the same).
fn texture_bytes() -> u64 {
    crate::resource::filled_bytes() + crate::tiles::given_total() + crate::pool::texture_room()
}

/// Takes the system's numbers (`crate::host::Host::video_memory`: the
/// card's budget and use, the shared group's budget and use) as the
/// budget's reading. Once a second from `crate::pool::room`, and at once
/// when the system's budget changed ([`poll`]).
pub(crate) fn observe(memory: Option<[u64; 4]>) {
    if !on() {
        return;
    }
    let Some([budget, used, shared_budget, shared_used]) = memory else {
        return;
    };
    let limit = limit_of(budget, margin_pct());
    let overflowing = overflowing_of(shared_budget, shared_used, shared_pct());
    let prev = Pressure::from_u8(PRESSURE.load(Relaxed));
    let now = next_pressure(prev, used, limit, overflowing);
    PRESSURE.store(now as u8, Relaxed);
    // Overflowing, nothing may grow, whatever the card's own use says.
    ROOM.store(if overflowing { 0 } else { limit.saturating_sub(used) }, Relaxed);
    OVERFLOWING.store(overflowing, Relaxed);
    let textures = texture_bytes();
    let texture_budget = texture_budget_of(limit, used, textures);
    TEXTURES[0].store(texture_budget, Relaxed);
    TEXTURES[1].store(textures, Relaxed);
    READINGS[0].fetch_add(1, Relaxed);
    READINGS[1].fetch_add(u64::from(now == Pressure::Over), Relaxed);
    let n = READINGS[0].load(Relaxed);
    if now != prev || n.is_multiple_of(30) {
        tracing::info!(
            "card memory budget (VICTORY_VRAM_BUDGET): {:?}{} - {} MB in use against a limit of {} MB ({} % of a budget of {} MB); textures {} MB of a texture budget of {} MB; the PC's shared with the card {} of {} MB{}; {} of {} readings over; mip drop {} ({} copies made without their top levels, {} MB left out, {} made whole again for the card's copies)",
            now,
            if now != prev { format!(" (was {prev:?})") } else { String::new() },
            used >> 20,
            limit >> 20,
            100 - margin_pct(),
            budget >> 20,
            textures >> 20,
            texture_budget >> 20,
            shared_used >> 20,
            shared_budget >> 20,
            if overflowing { " - overflowing: the texture side shrinks" } else { "" },
            READINGS[1].load(Relaxed),
            n,
            mip_drop(),
            DROPPED[0].load(Relaxed),
            DROPPED[1].load(Relaxed) >> 20,
            DROPPED[2].load(Relaxed),
        );
    }
}

/// Levels left out at the top of new host copies of large textures, by
/// pressure: none with room, one when tight, two when over.
pub(crate) fn drop_for(pressure: Pressure) -> u32 {
    match pressure {
        Pressure::Room => 0,
        Pressure::Tight => 1,
        Pressure::Over => 2,
    }
}

/// A fixed mip drop from `VICTORY_TEXTURE_MIP_DROP` (`primary`) or, unset,
/// from VILauncher's `VICTORY_TEXTURE_DROP_MIPS` (`alias`): 0 to 3 levels;
/// `None` (adaptive) for neither, `auto`/`adaptive` or what is no number.
pub(crate) fn parse_drop(primary: Option<&str>, alias: Option<&str>) -> Option<u32> {
    let value = primary.or(alias)?.trim();
    if value.eq_ignore_ascii_case("auto") || value.eq_ignore_ascii_case("adaptive") {
        return None;
    }
    value.parse::<u32>().ok().map(|n| n.min(3))
}

/// The drop: the fixed one if set, else by pressure while the budget is
/// kept, else none.
pub(crate) fn pick_drop(fixed: Option<u32>, budget_on: bool, pressure: Pressure) -> u32 {
    match fixed {
        Some(n) => n,
        None if budget_on => drop_for(pressure),
        None => 0,
    }
}

/// `VICTORY_TEXTURE_MIP_DROP` (or `VICTORY_TEXTURE_DROP_MIPS`) as read once.
fn fixed_drop() -> Option<u32> {
    static FIXED: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *FIXED.get_or_init(|| {
        let primary = std::env::var("VICTORY_TEXTURE_MIP_DROP").ok();
        let alias = std::env::var("VICTORY_TEXTURE_DROP_MIPS").ok();
        let fixed = parse_drop(primary.as_deref(), alias.as_deref());
        tracing::info!(
            fixed = ?fixed,
            adaptive = fixed.is_none() && on(),
            "texture mip drop: new host copies of placed textures of 1024x1024 and more start that many levels down              (VICTORY_TEXTURE_MIP_DROP=<0-3> fixed, unset: 0/1/2 by the card's budget)"
        );
        fixed
    })
}

/// The levels new host copies of large textures leave out now.
pub(crate) fn mip_drop() -> u32 {
    pick_drop(fixed_drop(), on(), pressure())
}

/// Host copies made with levels left out by the drop, and the bytes those
/// levels would have taken; copies made whole again because the card
/// copies into or out of the texture.
pub(crate) static DROPPED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Whether host memory is given residency priorities by its use
/// (`VICTORY_RESIDENCY_PRIORITY`, on by default; `=0`: all at the system's
/// normal, and no texture block evicted): render targets, depth textures
/// and the staging blocks high (not the shader-visible descriptor heaps: a
/// priority on one removed the device in the tests on an RTX 4060); texture
/// blocks normal, low when no texture in them was used for 10 s
/// (`crate::pool::room`); empty texture blocks evicted while the card is
/// over its budget, and made resident again before a piece of one is used.
/// What the system must move out of the card when it is full is then what
/// was not used, not what every frame draws into.
pub(crate) fn priorities_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_RESIDENCY_PRIORITY").is_none_or(|v| v != "0"))
}

/// A residency priority ([`prioritize`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Priority {
    Low,
    Normal,
    High,
}

/// Sets `object`'s (a heap or a resource of the host device) residency
/// priority, with [`priorities_on`].
#[cfg(windows)]
pub(crate) fn prioritize(object: &impl windows::core::Interface, priority: Priority) {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::Interface;
    if !priorities_on() {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let (Ok(device), Ok(pageable)) = (host.device.cast::<ID3D12Device1>(), object.cast::<ID3D12Pageable>()) else {
        return;
    };
    let value = match priority {
        Priority::Low => D3D12_RESIDENCY_PRIORITY_LOW,
        Priority::Normal => D3D12_RESIDENCY_PRIORITY_NORMAL,
        Priority::High => D3D12_RESIDENCY_PRIORITY_HIGH,
    };
    // SAFETY: one live object of the device and its priority.
    let set = unsafe { device.SetResidencyPriority(1, &Some(pageable), &value) };
    PRIORITIES[priority as usize].fetch_add(1, Relaxed);
    if let Err(e) = set {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(error = %e, "a residency priority was refused"));
    }
}

/// Residency priorities set since the start: low, normal, high.
pub(crate) static PRIORITIES: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// The system's notification that the budget changed: asked without
/// waiting, at most every tenth of a second (`crate::resource::room_lately`),
/// and when it was signalled the budget is read again at once.
pub(crate) fn poll() {
    #[cfg(windows)]
    if on() && notice::signalled() {
        tracing::info!("the system changed the card's memory budget: read again");
        observe(crate::host::host().and_then(|h| h.video_memory()));
    }
}

#[cfg(windows)]
mod notice {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory4};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    /// The event, kept with the adapter it was registered on.
    struct Notice {
        event: HANDLE,
        _adapter: IDXGIAdapter3,
    }
    // SAFETY: an event handle and a free-threaded DXGI object.
    unsafe impl Send for Notice {}
    unsafe impl Sync for Notice {}

    fn notice() -> Option<&'static Notice> {
        static NOTICE: std::sync::OnceLock<Option<Notice>> = std::sync::OnceLock::new();
        NOTICE
            .get_or_init(|| {
                let host = crate::host::host()?;
                // SAFETY: plain queries and object creation; the event lives
                // for the process, as the registration does.
                unsafe {
                    let luid = host.device.GetAdapterLuid();
                    let factory: IDXGIFactory4 = CreateDXGIFactory1().ok()?;
                    let adapter: IDXGIAdapter3 = factory.EnumAdapterByLuid(luid).ok()?;
                    let event = CreateEventW(None, false, false, None).ok()?;
                    let cookie = adapter.RegisterVideoMemoryBudgetChangeNotificationEvent(event).ok();
                    tracing::info!(registered = cookie.is_some(), "the card's memory budget: the system's change notification");
                    cookie?;
                    Some(Notice { event, _adapter: adapter })
                }
            })
            .as_ref()
    }

    /// Whether the system signalled a change since the last asking (the
    /// event resets itself).
    pub(super) fn signalled() -> bool {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = crate::host::coarse_ms();
        let last = LAST.load(Relaxed);
        if now < last + 100 || LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
            return false;
        }
        let Some(n) = notice() else { return false };
        // SAFETY: a live event of ours.
        unsafe { WaitForSingleObject(n.event, 0) == WAIT_OBJECT_0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn the_limit_is_the_budget_less_the_margin() {
        assert_eq!(limit_of(100 * MB, 8), 92 * MB);
        assert_eq!(limit_of(0, 8), 0);
        // RTX 4060: 7,188 MB of budget, 6,613 MB for everything.
        assert_eq!(limit_of(7188 * MB, 8) >> 20, 6612);
    }

    #[test]
    fn the_shared_group_overflows_past_its_share() {
        assert!(!overflowing_of(7448 * MB, 4846 * MB, 80));
        assert!(overflowing_of(7448 * MB, 6554 * MB, 80));
        assert!(!overflowing_of(0, 6554 * MB, 80));
        assert!(!overflowing_of(100, 80, 80));
        assert!(overflowing_of(100, 81, 80));
    }

    #[test]
    fn pressure_rises_at_ninety_and_the_limit_and_falls_with_a_margin() {
        use Pressure::*;
        let limit = 1000;
        assert_eq!(next_pressure(Room, 800, limit, false), Room);
        assert_eq!(next_pressure(Room, 901, limit, false), Tight);
        assert_eq!(next_pressure(Room, 1000, limit, false), Over);
        // Over stays down to 97 %, then tight.
        assert_eq!(next_pressure(Over, 975, limit, false), Over);
        assert_eq!(next_pressure(Over, 960, limit, false), Tight);
        // Tight stays down to 85 %.
        assert_eq!(next_pressure(Tight, 860, limit, false), Tight);
        assert_eq!(next_pressure(Tight, 840, limit, false), Room);
        assert_eq!(next_pressure(Over, 500, limit, false), Room);
        // Overflowing is over, whatever the card's own use.
        assert_eq!(next_pressure(Room, 100, limit, true), Over);
        // No budget: nothing to keep.
        assert_eq!(next_pressure(Over, 100, 0, true), Room);
    }

    #[test]
    fn the_evidence_run_was_over() {
        // play-vn-20261128-161158 at 19:15:21: 6,930 MB in use of a budget
        // of 6,367 MB, the texture queue saying "room".
        let limit = limit_of(6367 * MB, 8);
        assert_eq!(next_pressure(Pressure::Room, 6930 * MB, limit, false), Pressure::Over);
        assert_eq!(limit.saturating_sub(6930 * MB), 0);
    }

    #[test]
    fn the_drop_follows_the_pressure_unless_fixed() {
        use Pressure::*;
        assert_eq!([Room, Tight, Over].map(drop_for), [0, 1, 2]);
        assert_eq!(pick_drop(None, true, Over), 2);
        assert_eq!(pick_drop(None, true, Tight), 1);
        assert_eq!(pick_drop(None, true, Room), 0);
        assert_eq!(pick_drop(None, false, Over), 0);
        assert_eq!(pick_drop(Some(0), true, Over), 0);
        assert_eq!(pick_drop(Some(3), true, Room), 3);
    }

    #[test]
    fn the_drop_is_read_from_either_name() {
        assert_eq!(parse_drop(None, None), None);
        assert_eq!(parse_drop(Some("1"), None), Some(1));
        assert_eq!(parse_drop(Some(" 0 "), Some("2")), Some(0));
        assert_eq!(parse_drop(None, Some("2")), Some(2));
        assert_eq!(parse_drop(Some("9"), None), Some(3));
        assert_eq!(parse_drop(Some("auto"), Some("2")), None);
        assert_eq!(parse_drop(Some("x"), None), None);
    }

    #[test]
    fn the_texture_budget_is_what_the_rest_leaves() {
        // 6,000 in use of which 2,500 textures, limit 6,600: 4,100 for textures.
        assert_eq!(texture_budget_of(6600, 6000, 2500), 3100);
        assert_eq!(texture_budget_of(6600, 6000, 6000), 6600);
        // Everything else over the limit: none.
        assert_eq!(texture_budget_of(6600, 9000, 1000), 0);
    }
}
