// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::config::Config;

#[test]
fn theme_toggle_cycles_all_modes() {
    assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
    assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Nineties);
    assert_eq!(ThemeMode::Nineties.toggle(), ThemeMode::Neon);
    assert_eq!(ThemeMode::Neon.toggle(), ThemeMode::Dark);
}

#[test]
fn theme_from_str() {
    assert_eq!(ThemeMode::from_name("dark"), Some(ThemeMode::Dark));
    assert_eq!(ThemeMode::from_name("light"), Some(ThemeMode::Light));
    assert_eq!(ThemeMode::from_name("90s"), Some(ThemeMode::Nineties));
    assert_eq!(ThemeMode::from_name("neon"), Some(ThemeMode::Neon));
    assert_eq!(ThemeMode::from_name("unknown"), None);
}

#[test]
fn theme_names() {
    assert_eq!(ThemeMode::Dark.name(), "dark");
    assert_eq!(ThemeMode::Light.name(), "light");
    assert_eq!(ThemeMode::Nineties.name(), "90s");
    assert_eq!(ThemeMode::Neon.name(), "neon");
}

// Written by its name, read by serde.
#[test]
fn a_look_is_read_back_by_the_names_it_is_written_with() {
    for theme in ThemeMode::ALL {
        for background in [Background::Terminal, Background::Own] {
            let line = format!("{} = \"{}\"", theme.name(), background.name());
            let config: Config = toml::from_str(&format!("[app.backgrounds]\n{line}")).unwrap();
            let read = config.app.backgrounds;
            assert_eq!(read, BTreeMap::from([(theme, background)]), "{line}");
        }
    }
}

#[test]
fn a_mistake_in_a_background_is_explained() {
    for (line, expected) in [
        ("neon = \"transparent\"", "expected `terminal` or `own`"),
        ("\"néon\" = \"own\"", "neon"),
    ] {
        let text = format!("[app.backgrounds]\n{line}");
        let error = toml::from_str::<Config>(&text).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}
