//! Noticing that the machine slept, so a provider process it left behind is
//! replaced instead of reused.
//!
//! A laptop that suspends moves the wall clock on while the awake clock stops
//! (Linux `CLOCK_MONOTONIC`, macOS's uptime clock, and `QueryUnbiasedInterruptTime`
//! on Windows). When the two disagree by more than [`SLEEP_JUMP_LIMIT`], every
//! connection with no running turn is marked stale: its next prompt starts a
//! fresh process and resumes the provider session. A turn that is producing
//! output is never touched.

use super::*;

/// A monotonic count of the time the machine has been awake, sleep and
/// hibernation left out.
///
/// Rust's `Instant` cannot be used on Windows: it is `QueryPerformanceCounter`,
/// which Microsoft documents as counting ticks while the machine sleeps, so the
/// wall clock and `Instant` agree through a suspend and [`slept`] never fires.
/// `QueryUnbiasedInterruptTime` is the documented awake clock there. On Linux
/// and macOS `Instant` already stops during sleep, so it is the awake clock.
#[cfg(windows)]
pub(crate) fn awake_now() -> std::time::Duration {
    // windows-sys 0.61.2 does not generate this function, so it is declared
    // here. Its real signature takes an out pointer and returns BOOL; a
    // no-argument `-> u64` declaration links but writes through a garbage
    // pointer (learned by running the test below, which crashed).
    #[link(name = "kernel32")]
    extern "system" {
        /// Writes 100 ns ticks since boot, not counting sleep or hibernation.
        fn QueryUnbiasedInterruptTime(unbiased_time: *mut u64) -> i32;
    }
    let mut ticks = 0u64;
    // SAFETY: a plain Win32 query writing one u64 into a live local.
    let ok = unsafe { QueryUnbiasedInterruptTime(&mut ticks) };
    debug_assert!(ok != 0, "QueryUnbiasedInterruptTime failed");
    std::time::Duration::from_nanos(ticks.saturating_mul(100))
}

#[cfg(not(windows))]
pub(crate) fn awake_now() -> std::time::Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// How much further the wall clock must move than the monotonic clock before a
/// tick is treated as a sleep rather than ordinary scheduling delay.
pub(crate) const SLEEP_JUMP_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);
/// How often the two clocks are compared.
const TICK: std::time::Duration = std::time::Duration::from_secs(15);

/// True when the wall clock moved much further than the monotonic clock.
pub(crate) fn slept(wall: std::time::Duration, monotonic: std::time::Duration) -> bool {
    wall.saturating_sub(monotonic) > SLEEP_JUMP_LIMIT
}

/// Marks every idle provider connection stale. Returns how many were marked.
/// A conversation with a running turn keeps its connection: a working turn is
/// never killed by this.
pub(crate) async fn mark_idle_connections_stale_on_sleep(
    st: &AppState,
    wall: std::time::Duration,
    monotonic: std::time::Duration,
) -> usize {
    if !slept(wall, monotonic) { return 0; }
    let sessions = st.sessions.lock().await.iter().map(|(id, active)| (id.clone(), active.adapter.clone())).collect::<Vec<_>>();
    let active: HashSet<String> = st.active_turns.lock().await.keys().cloned().collect();
    let mut marked = 0;
    for (session_id, adapter) in sessions {
        if active.contains(&session_id) { continue; }
        adapter.mark_stale(&session_id).await;
        marked += 1;
    }
    marked
}

/// How often the host's network addresses are compared, so a VPN dialling in
/// or a Wi-Fi switch probes every machine link at once (29 December 2026).
const ADDRESS_TICK: std::time::Duration = std::time::Duration::from_secs(5);

pub(crate) async fn sleep_watch_loop(st: AppState) {
    let mut timer = tokio::time::interval(TICK);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut address_timer = tokio::time::interval(ADDRESS_TICK);
    address_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_addresses = crate::machine_stream::network_addresses().unwrap_or_default();
    let mut last_wall = std::time::SystemTime::now();
    let mut last_awake = awake_now();
    loop {
        tokio::select! {
            _ = timer.tick() => {
                let now_wall = std::time::SystemTime::now();
                let wall = now_wall.duration_since(last_wall).unwrap_or_default();
                let now_awake = awake_now();
                let awake = now_awake.saturating_sub(last_awake);
                let marked = mark_idle_connections_stale_on_sleep(&st, wall, awake).await;
                if slept(wall, awake) {
                    // The machine woke: probe every link and stream at once and
                    // reset the backoff instead of waiting for the idle probe.
                    let _ = marked;
                    crate::machine_stream::wake_all(&st);
                }
                last_wall = now_wall;
                last_awake = now_awake;
            }
            _ = address_timer.tick() => {
                let current = crate::machine_stream::network_addresses();
                crate::machine_stream::on_address_tick(&st, &mut last_addresses, current);
            }
            _ = st.stopping.notified() => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The comparison itself takes fed values, as the loop feeds it the two
    /// clock readings; a test cannot suspend the machine.
    #[test]
    fn a_sleep_sized_gap_is_sleep_only_when_the_awake_clock_did_not_move() {
        assert!(slept(std::time::Duration::from_secs(7_200), std::time::Duration::from_secs(15)),
            "two hours of wall clock with 15 s awake is a sleep");
        assert!(!slept(std::time::Duration::from_secs(615), std::time::Duration::from_secs(600)),
            "ten busy minutes move both clocks together");
        assert!(!slept(std::time::Duration::from_secs(16), std::time::Duration::from_secs(15)),
            "an ordinary tick is not a sleep");
    }

    /// Proves the platform call works and is monotonic. It cannot prove that
    /// Windows leaves sleep out without a real suspend.
    #[test]
    fn the_awake_clock_advances_while_the_process_runs() {
        let first = awake_now();
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(awake_now() > first, "the awake clock moves while the process runs");
    }
}
