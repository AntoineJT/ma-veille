// SPDX-License-Identifier: GPL-3.0-or-later

//! What the CI looks at in an update of Renovate, which can be merged with no reader.
//!
//! ```sh
//! cargo xtask check-update COMMIT    # what changed since COMMIT; exits 1 to stop the merge
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, exit};

const LOCK: &str = "Cargo.lock";

pub fn check(before: &str) {
    let old_lock = output("git", &["show", &format!("{before}:{LOCK}")]).unwrap();
    let new_lock = output("git", &["show", &format!("HEAD:{LOCK}")]).unwrap();
    let mut refused = Vec::new();
    for Downgrade { name, from, to } in downgrades(&old_lock, &new_lock) {
        match yanked(&name, &from) {
            Ok(true) => println!("OK  {name} {from} -> {to}: {from} was withdrawn from crates.io"),
            Ok(false) => refused.push(format!(
                "{name} {from} -> {to}: an older version, which may lack a fix taken by hand"
            )),
            Err(e) => refused.push(format!("{name} {from} -> {to}: {e}")),
        }
    }
    for reason in &refused {
        println!("KO  {reason}");
    }
    if !refused.is_empty() {
        exit(1);
    }
    println!("OK  nothing in this update needs a reader");
}

#[derive(Debug, PartialEq)]
struct Downgrade {
    name: String,
    from: String,
    to: String,
}

/// The versions replaced by older ones only. Several versions of a crate can be locked: one
/// that goes away while the others stay is no downgrade.
fn downgrades(old_lock: &str, new_lock: &str) -> Vec<Downgrade> {
    let new = versions(new_lock);
    let mut found = Vec::new();
    for (name, old) in versions(old_lock) {
        let Some(now) = new.get(name) else { continue };
        let added: Vec<_> = now.difference(&old).collect();
        for from in old.difference(now) {
            // syn 2 is not replaced by syn 3 when both are locked.
            let mut replacing = added.clone();
            replacing.retain(|to| compatible(to, from));
            if replacing.is_empty() {
                replacing.clone_from(&added);
            }
            let newest = replacing.iter().max_by_key(|v| number(v));
            if let Some(to) = newest.filter(|to| number(to) < number(from)) {
                found.push(Downgrade {
                    name: name.to_string(),
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
        }
    }
    found
}

fn versions(lock: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let mut versions = BTreeMap::<_, BTreeSet<_>>::new();
    for package in lock.split("[[package]]").skip(1) {
        let field = |key: &str| {
            let line = package.lines().find_map(|line| line.strip_prefix(key));
            line.unwrap().trim_matches('"')
        };
        versions
            .entry(field("name = "))
            .or_default()
            .insert(field("version = "));
    }
    versions
}

/// `1.2.3-rc.1+build` as 1, 2, 3.
fn number(version: &str) -> Vec<u64> {
    let core = version.split(['-', '+']).next().unwrap();
    core.split('.').map(|part| part.parse().unwrap()).collect()
}

/// As Cargo sees it: 1.2 and 1.3, not 0.2 and 0.3.
fn compatible(a: &str, b: &str) -> bool {
    let (a, b) = (number(a), number(b));
    a[0] == b[0] && (a[0] > 0 || a[1] == b[1])
}

fn yanked(name: &str, version: &str) -> Result<bool, String> {
    let url = format!("https://crates.io/api/v1/crates/{name}/{version}");
    let agent = "ma-veille-xtask";
    let answer = output("curl", &["-sSfL", "--max-time", "30", "-A", agent, &url])?;
    let answer: serde_json::Value = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
    let yanked = answer["version"]["yanked"].as_bool();
    yanked.ok_or_else(|| "crates.io does not say whether it was withdrawn".to_string())
}

fn output(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program).args(args).output();
    let output = output.map_err(|e| format!("cannot run {program}: {e}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{program} failed: {}", error.trim()));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
