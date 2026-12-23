// SPDX-License-Identifier: GPL-3.0-or-later

use super::version_requested;

#[test]
fn version_flag_is_recognised_in_both_spellings() {
    assert!(version_requested(["ma-veille", "--version"]));
    assert!(version_requested(["ma-veille", "-V"]));
}

#[test]
fn no_flag_or_program_name_alone_is_not_a_version_request() {
    assert!(!version_requested(["ma-veille"]));
    assert!(!version_requested(["--version"]));
    assert!(!version_requested(["ma-veille", "--verbose"]));
}
