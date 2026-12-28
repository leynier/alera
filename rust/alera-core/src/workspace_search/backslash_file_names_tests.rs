//! On unix a backslash is an ordinary character of a file name.

use std::fs;
use std::path::Path;

use super::*;

/// Replaces `needle` with `pin` in the selected files of a preview.
pub(super) fn replace(
    root: &Path,
    selected: impl Fn(&WorkspaceSearchFileResult) -> bool,
) -> WorkspaceReplaceResult {
    let options = WorkspaceReplaceOptions {
        search: WorkspaceSearchOptions {
            workspace_path: root.to_str().unwrap().to_string(),
            query: "needle".to_string(),
            case_sensitive: true,
            whole_word: false,
            use_regex: false,
            include_pattern: None,
            exclude_pattern: None,
            include_ignored: false,
            max_results: None,
        },
        replacement: "pin".to_string(),
        preserve_case: false,
    };
    let preview = preview_workspace_replace(options.clone()).unwrap();
    let match_ids = preview
        .result
        .files
        .iter()
        .filter(|file| selected(file))
        .flat_map(|file| file.matches.iter().map(|found| found.id.clone()))
        .collect();
    replace_workspace_matches(WorkspaceReplaceRequest {
        options,
        match_ids,
        expected_files: preview
            .result
            .files
            .iter()
            .map(|file| WorkspaceReplaceFileExpectation {
                relative_path: file.relative_path.clone(),
                content_token: file.content_token.clone(),
            })
            .collect(),
    })
    .unwrap()
}

#[test]
fn replace_changes_only_the_file_of_the_selected_match() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["a\\b.txt", "a/b.txt"];
    fs::create_dir(dir.path().join("a")).unwrap();
    for name in names {
        fs::write(dir.path().join(name), "needle\n").unwrap();
    }
    let result = replace(dir.path(), |file| file.relative_path == names[0]);
    assert_eq!(result.files_changed, 1, "{:?}", result.conflicts);
    let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
    assert_eq!(read(names[0]), "pin\n");
    assert_eq!(read(names[1]), "needle\n");
}
