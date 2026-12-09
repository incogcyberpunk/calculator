//! When the process stays and when it goes.
//!
//! Closing the window only hides it, so the next launch is instant. A hidden
//! window that nobody reopens for [`IDLE`] lets the process save and exit,
//! which hands its memory back. This module holds the rules; the UI calls in
//! when the window shows or hides and arms a timer from what comes back.

use std::time::Duration;

/// How long a hidden window keeps the process alive.
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// `CALCULATOR_IDLE_SECS` shortens the wait, for testing.
pub fn idle_from_env() -> Duration {
    std::env::var("CALCULATOR_IDLE_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map_or(IDLE, Duration::from_secs)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Shown,
    /// Hidden since this time, in seconds on the caller's clock.
    Hidden { since: u64 },
    /// Time to save and exit.
    Quitting,
}

/// What the caller should do with its timer after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    /// Fire after this long.
    Arm(Duration),
    Cancel,
    Keep,
}

#[derive(Debug)]
pub struct Lifecycle {
    pub state: State,
    idle: Duration,
}

impl Lifecycle {
    pub fn new(idle: Duration) -> Lifecycle {
        Lifecycle { state: State::Shown, idle }
    }

    pub fn shown(&mut self) -> Timer {
        match self.state {
            State::Quitting => Timer::Keep,
            State::Shown => Timer::Keep,
            State::Hidden { .. } => {
                self.state = State::Shown;
                Timer::Cancel
            }
        }
    }

    pub fn hidden(&mut self, now: u64) -> Timer {
        match self.state {
            State::Shown => {
                self.state = State::Hidden { since: now };
                Timer::Arm(self.idle)
            }
            // Hiding twice must not push the deadline back.
            State::Hidden { .. } | State::Quitting => Timer::Keep,
        }
    }

    /// The timer fired. Returns true when the process should save and exit.
    /// A timer that fires early, or after the window came back, is ignored.
    pub fn timer_fired(&mut self, now: u64) -> bool {
        match self.state {
            State::Hidden { since } if now.saturating_sub(since) + 1 >= self.idle.as_secs() => {
                self.state = State::Quitting;
                true
            }
            _ => false,
        }
    }
}

/// What the window is: an ordinary app window, or a layer-shell popup
/// anchored under the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Window,
    Popup,
}

/// How you launched it: plain `calculator`, or `calculator --popup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Window,
    Popup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Show this surface, building it if there is none yet.
    Show(Surface),
    Hide,
    /// Throw the current surface away and show the other kind.
    Rebuild(Surface),
}

/// What a launch does, given what is on screen. `--popup` toggles, so the
/// same waybar click or keybind opens and closes it; a plain launch always
/// brings up the window. Without layer shell (X11, GNOME), `--popup` works
/// the same way on an ordinary window.
pub fn decide(request: Request, current: Option<(Surface, bool)>, popup_supported: bool) -> Decision {
    let target = match request {
        Request::Popup if popup_supported => Surface::Popup,
        _ => Surface::Window,
    };
    match current {
        None => Decision::Show(target),
        Some((s, visible)) if s == target => {
            if request == Request::Popup && visible { Decision::Hide } else { Decision::Show(target) }
        }
        Some(_) => Decision::Rebuild(target),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEN: Duration = Duration::from_secs(600);

    #[test]
    fn popup_toggles() {
        use Decision::*;
        use Surface as S;
        // Nothing built yet.
        assert_eq!(decide(Request::Popup, None, true), Show(S::Popup));
        assert_eq!(decide(Request::Window, None, true), Show(S::Window));
        // --popup on a shown popup hides it; on a hidden one shows it.
        assert_eq!(decide(Request::Popup, Some((S::Popup, true)), true), Hide);
        assert_eq!(decide(Request::Popup, Some((S::Popup, false)), true), Show(S::Popup));
        // A plain launch never hides: it brings the window up, replacing a popup.
        assert_eq!(decide(Request::Window, Some((S::Window, true)), true), Show(S::Window));
        assert_eq!(decide(Request::Window, Some((S::Popup, true)), true), Rebuild(S::Window));
        assert_eq!(decide(Request::Window, Some((S::Popup, false)), true), Rebuild(S::Window));
        // --popup while the window is up turns it into the popup.
        assert_eq!(decide(Request::Popup, Some((S::Window, true)), true), Rebuild(S::Popup));
        assert_eq!(decide(Request::Popup, Some((S::Window, false)), true), Rebuild(S::Popup));
    }

    #[test]
    fn without_layer_shell_popup_means_the_window() {
        use Decision::*;
        use Surface as S;
        assert_eq!(decide(Request::Popup, None, false), Show(S::Window));
        assert_eq!(decide(Request::Popup, Some((S::Window, true)), false), Hide);
        assert_eq!(decide(Request::Popup, Some((S::Window, false)), false), Show(S::Window));
        assert_eq!(decide(Request::Window, Some((S::Window, true)), false), Show(S::Window));
    }

    #[test]
    fn hide_arms_and_show_cancels() {
        let mut l = Lifecycle::new(TEN);
        assert_eq!(l.hidden(0), Timer::Arm(TEN));
        assert_eq!(l.shown(), Timer::Cancel);
        assert_eq!(l.state, State::Shown);
        assert!(!l.timer_fired(600));
    }

    #[test]
    fn quits_after_the_idle_time() {
        let mut l = Lifecycle::new(TEN);
        l.hidden(100);
        assert!(!l.timer_fired(300));
        assert!(l.timer_fired(700));
        assert_eq!(l.state, State::Quitting);
        // Once quitting, nothing reopens it or quits twice.
        assert_eq!(l.shown(), Timer::Keep);
        assert!(!l.timer_fired(800));
    }

    #[test]
    fn repeated_hide_keeps_the_first_deadline() {
        let mut l = Lifecycle::new(TEN);
        l.hidden(0);
        assert_eq!(l.hidden(500), Timer::Keep);
        assert!(l.timer_fired(600));
    }

    #[test]
    fn reopen_just_before_the_deadline() {
        let mut l = Lifecycle::new(TEN);
        l.hidden(0);
        l.shown();
        // A stale timer from the first hide fires: ignored.
        assert!(!l.timer_fired(600));
        assert_eq!(l.hidden(601), Timer::Arm(TEN));
        assert!(!l.timer_fired(1000));
        assert!(l.timer_fired(1201));
    }

    #[test]
    fn repeated_show_hide() {
        let mut l = Lifecycle::new(TEN);
        for t in 0..50 {
            assert_eq!(l.hidden(t * 10), Timer::Arm(TEN));
            assert_eq!(l.shown(), Timer::Cancel);
        }
        assert_eq!(l.state, State::Shown);
    }
}
