// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn an_empty_or_missing_variable_chooses_no_folder() {
    assert_eq!(chosen_dir(None), None);
    assert_eq!(chosen_dir(Some(OsString::new())), None);
    assert_eq!(
        chosen_dir(Some("/tmp/other".into())),
        Some(PathBuf::from("/tmp/other"))
    );
}
