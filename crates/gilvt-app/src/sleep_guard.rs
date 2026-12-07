//! Keeps the Mac from idle-sleeping while an Agent works on a turn (`[agent] prevent_sleep`, on by default).
//!
//! One IOKit `PreventUserIdleSystemSleep` assertion for the whole app, held while any live session — on this
//! Mac or over ssh — is thinking or running a tool. The display may still sleep and lock; closing a laptop lid
//! on battery still sleeps. macOS drops the assertion if gilvt exits, so it never outlives the app.

use std::time::{Duration, Instant};

use gilvt_agent::Session;
use gpui::{App, Global};

/// A running session that has not changed for this long no longer holds the Mac awake (a lost `Stop` hook).
pub const STALE: Duration = Duration::from_secs(60 * 60);

/// Whether the Mac should be kept awake: `enabled` and some live session is mid-turn and not stale.
pub fn wanted<'a>(enabled: bool, sessions: impl IntoIterator<Item = &'a Session>, now: Instant) -> usize {
    if !enabled {
        return 0;
    }
    sessions
        .into_iter()
        .filter(|s| s.is_live() && s.status.is_running() && now.saturating_duration_since(s.updated) < STALE)
        .count()
}

#[derive(Default)]
pub struct SleepGuard {
    assertion: Option<u32>,
    /// Sessions keeping the Mac awake at the last sync.
    sessions: usize,
}

impl Global for SleepGuard {}

/// Takes or releases the assertion to match the sessions now. Cheap: called after every registry change and
/// on the agents' 1 s poll (stale turns, settings reloads).
pub fn sync(cx: &mut App) {
    let enabled = cx.try_global::<crate::theme::AppSettings>().is_none_or(|s| s.0.agent.prevent_sleep);
    let Some(agents) = cx.try_global::<crate::agents::Agents>() else { return };
    let n = wanted(enabled, agents.registry().sessions(), Instant::now());
    let guard = cx.default_global::<SleepGuard>();
    guard.sessions = n;
    match (n > 0, guard.assertion) {
        (true, None) => guard.assertion = iokit::prevent_idle_sleep(),
        (false, Some(id)) => {
            iokit::release(id);
            guard.assertion = None;
        }
        _ => {}
    }
}

/// DebugState's top-level `sleep_guard`.
pub fn debug(cx: &App) -> crate::debug_state::SleepGuardState {
    let enabled = cx.try_global::<crate::theme::AppSettings>().is_none_or(|s| s.0.agent.prevent_sleep);
    let (active, sessions) = cx.try_global::<SleepGuard>().map(|g| (g.assertion.is_some(), g.sessions)).unwrap_or_default();
    crate::debug_state::SleepGuardState { enabled, active, sessions }
}

mod iokit {
    use objc2_foundation::NSString;
    use std::ffi::c_void;

    const LEVEL_ON: u32 = 255;

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPMAssertionCreateWithName(kind: *const c_void, level: u32, name: *const c_void, id: *mut u32) -> i32;
        fn IOPMAssertionRelease(id: u32) -> i32;
    }

    /// NSString is toll-free bridged to CFString.
    pub fn prevent_idle_sleep() -> Option<u32> {
        let kind = NSString::from_str("PreventUserIdleSystemSleep");
        let name = NSString::from_str("gilvt: an Agent is working");
        let mut id = 0u32;
        let r = unsafe {
            IOPMAssertionCreateWithName(
                objc2::rc::Retained::as_ptr(&kind).cast(),
                LEVEL_ON,
                objc2::rc::Retained::as_ptr(&name).cast(),
                &mut id,
            )
        };
        if r == 0 {
            Some(id)
        } else {
            eprintln!("gilvt: could not prevent idle sleep (IOKit {r:#x})");
            None
        }
    }

    pub fn release(id: u32) {
        unsafe { IOPMAssertionRelease(id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gilvt_agent::{local_key, AgentKind, Status};

    fn session(id: &str, status: Status, updated: Instant) -> Session {
        let mut s = Session::new(local_key(AgentKind::Claude, id), updated);
        s.status = status;
        s
    }

    #[test]
    fn running_sessions_keep_awake() {
        let now = Instant::now();
        let s = [
            session("a", Status::Thinking, now),
            session("b", Status::Tool { label: "Bash(ls)".into() }, now),
            session("c", Status::Idle, now),
            session("d", Status::NeedsApproval { action: "x".into() }, now),
            session("e", Status::Ended, now),
        ];
        assert_eq!(wanted(true, &s, now), 2);
        assert_eq!(wanted(false, &s, now), 0);
    }

    #[test]
    fn stale_turn_lets_go() {
        let then = Instant::now();
        let s = [session("a", Status::Thinking, then)];
        assert_eq!(wanted(true, &s, then + STALE - Duration::from_secs(1)), 1);
        assert_eq!(wanted(true, &s, then + STALE), 0);
    }
}
