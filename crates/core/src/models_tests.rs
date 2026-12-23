// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn source_kind_roundtrip() {
    assert_eq!("brew".parse::<SourceKind>().unwrap(), SourceKind::Brew);
    assert_eq!("rss".parse::<SourceKind>().unwrap(), SourceKind::Rss);
    assert_eq!(SourceKind::Brew.as_str(), "brew");
    assert_eq!(SourceKind::Rss.as_str(), "rss");
}

#[test]
fn source_kind_unknown_defaults_to_rss() {
    assert_eq!("anything".parse::<SourceKind>().unwrap(), SourceKind::Rss);
    assert_eq!("".parse::<SourceKind>().unwrap(), SourceKind::Rss);
}
