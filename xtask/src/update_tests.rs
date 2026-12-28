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

const COMMIT: &str = "409a78585f16b1cb5a75497118d8054c35839b01";

#[test]
fn the_actions_a_diff_adds_are_read_once_each() {
    let diff = format!(
        "\
--- a/.github/workflows/ci.yml
+++ b/.github/workflows/ci.yml
-        uses: jdx/mise-action@138657d3802327733c2c415677eb495ff96a46ca # v5.6.0
+        uses: jdx/mise-action@{COMMIT} # v5.6.2
+      - uses: jdx/mise-action@{COMMIT} # v5.6.2 # zizmor: ignore[cache-poisoning]
+      - uses: actions/checkout@v7
+      - uses: ./.github/actions/setup
       - uses: owner/unchanged@{COMMIT} # v1
"
    );
    let action = Action {
        repository: "jdx/mise-action".to_string(),
        commit: COMMIT.to_string(),
        tag: "v5.6.2".to_string(),
    };
    assert_eq!(new_actions(&diff), [Ok(action)].into());
}

#[test]
fn an_action_whose_commit_or_tag_is_missing_cannot_be_checked() {
    let lines = [
        "owner/action@v1".to_string(),
        "owner/action@v1 # v1".to_string(),
        format!("owner/action@{COMMIT}"),
        "docker://alpine:3".to_string(),
    ];
    for line in lines {
        let found = new_actions(&format!("+      - uses: {line}\n"));
        assert!(found.iter().all(Result::is_err), "{line}: {found:?}");
        assert_eq!(found.len(), 1, "{line}");
    }
}
