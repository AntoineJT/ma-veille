// SPDX-License-Identifier: GPL-3.0-or-later

//! The terminal UI: its state, its themes, its drawing and its input events. A library
//! beside the binary, so that `cargo xtask screenshots` draws with it.

#![forbid(unsafe_code)]
// The screen is stderr too: errors go to the status bar.
#![deny(clippy::print_stderr)]
#![cfg_attr(
    test,
    expect(clippy::disallowed_methods, reason = "tests build items dated now")
)]

pub mod app;
pub mod events;
pub mod terminal;
pub mod theme;
pub mod ui;
