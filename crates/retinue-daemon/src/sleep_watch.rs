//! Noticing that the machine slept, so a provider process it left behind is
//! replaced instead of reused.
//!
//! A laptop that suspends keeps its monotonic clock running (or pauses it)
//! while the wall clock moves on. When the two disagree by more than
//! [`SLEEP_JUMP_LIMIT`], every connection with no running turn is marked stale:
//! its next prompt starts a fresh process and resumes the provider session. A
//! turn that is producing output is never touched.

use super::*;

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

pub(crate) async fn sleep_watch_loop(st: AppState) {
    let mut timer = tokio::time::interval(TICK);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_wall = std::time::SystemTime::now();
    let mut last_monotonic = Instant::now();
    loop {
        tokio::select! {
            _ = timer.tick() => {
                let now_wall = std::time::SystemTime::now();
                let wall = now_wall.duration_since(last_wall).unwrap_or_default();
                let monotonic = last_monotonic.elapsed();
                mark_idle_connections_stale_on_sleep(&st, wall, monotonic).await;
                last_wall = now_wall;
                last_monotonic = Instant::now();
            }
            _ = st.stopping.notified() => break,
        }
    }
}
