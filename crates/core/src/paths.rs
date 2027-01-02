// SPDX-License-Identifier: GPL-3.0-or-later

//! Where ma-veille keeps its own files.

use directories::ProjectDirs;
use std::ffi::OsString;
use std::path::PathBuf;

/// The environment variable naming one folder for the config and the database, in place of
/// the system's usual ones.
const HOME_VARIABLE: &str = "MA_VEILLE_HOME";

pub fn config_path() -> Option<PathBuf> {
    let dir = chosen_dir(std::env::var_os(HOME_VARIABLE))
        .or_else(|| project_dirs().map(|dirs| dirs.config_dir().to_path_buf()))?;
    Some(dir.join("config.toml"))
}

pub fn db_path() -> Option<PathBuf> {
    let dir = chosen_dir(std::env::var_os(HOME_VARIABLE))
        .or_else(|| project_dirs().map(|dirs| dirs.data_local_dir().to_path_buf()))?;
    Some(dir.join("ma-veille.db"))
}

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "ma-veille")
}

/// The folder the variable names; an empty value counts as none, as for the `XDG_*` ones.
fn chosen_dir(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
