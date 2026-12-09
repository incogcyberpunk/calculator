//! The parts of the calculator that need no GTK: the math engine, the session
//! model behind the window, and the rules for when the process quits. The
//! launcher and the GTK app both use them.

pub mod cli;
pub mod engine;
pub mod lifecycle;
pub mod motion;
pub mod session;
pub mod store;

/// The application ID: D-Bus name, desktop file name and Wayland app ID.
pub const APP_ID: &str = "dev.incog.calculator";

/// The D-Bus object path GApplication derives from [`APP_ID`].
pub const APP_PATH: &str = "/dev/incog/calculator";

/// Set by the launcher before it starts the app: its start time on the
/// monotonic clock in microseconds, so `--measure` counts from the real start.
pub const T0_ENV: &str = "CALCULATOR_T0";
