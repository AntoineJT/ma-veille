// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user chooses of the interface's look, by the names it has in config.toml.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
    #[serde(rename = "90s")]
    Nineties,
    Neon,
}

impl ThemeMode {
    /// Every theme, in the order `T` cycles through them.
    pub const ALL: [ThemeMode; 4] = [
        ThemeMode::Dark,
        ThemeMode::Light,
        ThemeMode::Nineties,
        ThemeMode::Neon,
    ];

    pub fn toggle(self) -> Self {
        let next = Self::ALL
            .iter()
            .position(|&t| t == self)
            .map_or(0, |i| i + 1);
        Self::ALL[next % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::Nineties => "90s",
            ThemeMode::Neon => "neon",
        }
    }

    /// The theme a `config.toml` name stands for; `None` for an unknown name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// What a theme is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    Terminal,
    Own,
}

impl Background {
    pub fn name(self) -> &'static str {
        match self {
            Background::Terminal => "terminal",
            Background::Own => "own",
        }
    }
}

/// What the user chooses with `T` and `b`.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub theme: ThemeMode,
    /// The themes whose background was chosen. The others follow `terminal_background`.
    pub backgrounds: BTreeMap<ThemeMode, Background>,
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
