//! The single event-loop message type: terminal input, runtime events, and a
//! spinner tick all funnel through one channel (the app-loop queue).

use crate::protocol::WireEvent;
use crossterm::event::Event as CEvent;

// Transient queue items consumed one at a time — never stored in bulk, so
// the size gap the additive Notification deferral fields opened between
// variants costs nothing worth an indirection.
#[allow(clippy::large_enum_variant)]
pub enum Msg {
    Term(CEvent),
    Rt(WireEvent),
    /// A line of backend boot/module chatter (the serve process's stderr) —
    /// surfaced on the splash status line so slow boots show what's loading.
    BootChatter(String),
    /// The backend's stdout closed (the serve process exited). Before
    /// `session.started` this is a boot failure (the splash would otherwise
    /// hang forever); mid-session it means the session is gone.
    BackendExited,
    Tick,
}
