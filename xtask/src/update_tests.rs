// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn lock(packages: &[(&str, &str)]) -> String {
    let packages = packages.iter().map(|(name, version)| {
        format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\ndependencies = [\n \"libc\",\n]\n\n")
    });
    "version = 4\n\n".to_string() + &packages.collect::<String>()
}

fn found(old: &[(&str, &str)], new: &[(&str, &str)]) -> Vec<String> {
    let found = downgrades(&lock(old), &lock(new)).into_iter();
    found
        .map(|d| format!("{} {} -> {}", d.name, d.from, d.to))
        .collect()
}

#[test]
fn a_version_replaced_by_an_older_one_is_a_downgrade() {
    let old = [("mio", "1.2.10"), ("tokio", "1.54.2")];
    let new = [("mio", "1.2.9"), ("tokio", "1.55.0")];
    assert_eq!(found(&old, &new), ["mio 1.2.10 -> 1.2.9"]);
}

#[test]
fn a_version_that_leaves_while_another_stays_is_no_downgrade() {
    let old = [("windows-sys", "0.52.0"), ("windows-sys", "0.61.2")];
    assert!(found(&old, &[("windows-sys", "0.52.0")]).is_empty());
    assert!(
        found(
            &old,
            &[("windows-sys", "0.52.0"), ("windows-sys", "0.101.0")]
        )
        .is_empty()
    );
}

#[test]
fn a_crate_added_or_removed_is_no_downgrade() {
    assert!(found(&[("mio", "1.2.4")], &[("slab", "0.4.0")]).is_empty());
}

#[test]
fn a_downgrade_is_seen_beside_a_version_that_stays() {
    let old = [("syn", "2.0.9"), ("syn", "3.0.11")];
    let new = [("syn", "2.0.9"), ("syn", "3.0.10")];
    assert_eq!(found(&old, &new), ["syn 3.0.11 -> 3.0.10"]);
}

#[test]
fn a_downgrade_is_seen_beside_another_version_that_goes_up() {
    let old = [("syn", "2.0.11"), ("syn", "3.0.1")];
    let new = [("syn", "2.0.10"), ("syn", "3.0.2")];
    assert_eq!(found(&old, &new), ["syn 2.0.11 -> 2.0.10"]);
}
