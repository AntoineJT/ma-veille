// SPDX-License-Identifier: GPL-3.0-or-later

//! What the CI looks at in an update of Renovate, which can be merged with no reader.
//!
//! ```sh
//! cargo xtask check-update COMMIT    # what changed since COMMIT; exits 1 to stop the merge
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, exit};
use std::time::{Duration, SystemTime};

const LOCK: &str = "Cargo.lock";
/// As for the crates (`.cargo/config.toml`) and Renovate.
const RELEASE_AGE: Duration = Duration::from_hours(7 * 24);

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
    let changes = output("git", &["diff", before, "HEAD", "--", ".github"]).unwrap();
    for action in new_actions(&changes) {
        match action.and_then(|action| trusted(&action)) {
            Ok(found) => println!("OK  {found}"),
            Err(e) => refused.push(e),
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

/// An action of someone else, pinned by its commit.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Action {
    repository: String,
    commit: String,
    tag: String,
}

/// The actions on the lines a diff adds, but GitHub's own, or why one cannot be checked.
fn new_actions(diff: &str) -> BTreeSet<Result<Action, String>> {
    let added = diff.lines().filter_map(|line| line.strip_prefix('+'));
    let used = added.filter_map(|line| {
        let line = line.trim_start().trim_start_matches("- ");
        line.strip_prefix("uses: ")
    });
    let others = used.filter(|name| {
        !["actions/", "github/", "./"]
            .iter()
            .any(|own| name.starts_with(own))
    });
    others
        .map(|line| {
            let action = || {
                let (path, version) = line.split_once('@')?;
                let (commit, tag) = version.split_once(" # ")?;
                let mut path = path.split('/');
                let hexadecimal = commit.bytes().all(|b| b.is_ascii_hexdigit());
                (commit.len() == 40 && hexadecimal).then_some(Action {
                    repository: format!("{}/{}", path.next()?, path.next()?),
                    commit: commit.to_string(),
                    tag: tag.split(' ').next()?.to_string(),
                })
            };
            action().ok_or_else(|| format!("{line}: not pinned as owner/name@commit # tag"))
        })
        .collect()
}

/// Its tag names this commit, which reached its main branch long enough ago for someone to
/// notice. The dates of a tag, a commit or a release prove nothing: whoever takes over the
/// repository writes the first two, and can move the tag of an old release. GitHub itself
/// dates the workflows it runs when a branch moves.
fn trusted(action: &Action) -> Result<String, String> {
    let Action {
        repository,
        commit,
        tag,
    } = action;
    let refuse = |why: &str| format!("{repository} {tag}: {why}");
    let ask = |path: &str, answer: &str| {
        let path = format!("repos/{repository}{path}");
        let answer = output("gh", &["api", &path, "--jq", answer]);
        answer.map_err(|e| refuse(&e))
    };
    if ask(&format!("/commits/refs%2Ftags%2F{tag}"), ".sha")?.trim() != commit {
        return Err(refuse("the tag is not the pinned commit"));
    }
    let branch = ask("", ".default_branch")?;
    let runs = format!(
        "/actions/runs?event=push&per_page=100&head_sha={commit}&branch={}",
        branch.trim()
    );
    let first = ask(&runs, "[.workflow_runs[].created_at | fromdate] | min")?;
    let Ok(first) = first.trim().parse() else {
        return Err(refuse("no sign that its main branch ever held this commit"));
    };
    let pushed = SystemTime::UNIX_EPOCH + Duration::from_secs(first);
    let age = SystemTime::now().duration_since(pushed).unwrap_or_default();
    let days = age.as_secs() / (24 * 60 * 60);
    if age < RELEASE_AGE {
        return Err(refuse(&format!(
            "reached its main branch {days} days ago, wait for 7"
        )));
    }
    Ok(format!(
        "{repository} {tag}: on its main branch for {days} days"
    ))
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
