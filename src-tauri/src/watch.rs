//! Shared watcher state, re-exported from the command module so tray and
//! shortcut handlers can reach it without depending on command internals.

pub use crate::commands::watch::WatchState;
