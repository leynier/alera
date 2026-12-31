//! The last check before a file is removed holds without any help of a caller.

use super::action_scope_tests::Checkout;
use super::working_tree_removal::remove_workspace_file;

#[test]
fn only_a_file_inside_the_workspace_is_removed() {
    let checkout = Checkout::new(false, &["src/a.txt"]);
    let outside = checkout.root.parent().unwrap().to_path_buf();
    std::os::unix::fs::symlink(&outside, checkout.root.join("link")).unwrap();
    checkout.write("sub/.GIT/file", "work");
    let workspace = checkout.path();
    let before = checkout.everything();
    for name in [
        "",
        ".",
        "./",
        "/",
        "//",
        "src/",
        "src//a.txt",
        "src/.",
        "..",
        "../outside.txt",
        "src/../src/a.txt",
        ".git",
        ".GIT",
        ".Git/HEAD",
        "sub/.GIT",
        "sub/.GIT/file",
        "sub/.git/x",
        "link/outside.txt",
        "link/two/keep.txt",
    ] {
        let result = remove_workspace_file(&workspace, name.as_bytes());
        assert!(result.is_err(), "{name:?}");
        assert!(checkout.everything() == before, "{name:?}");
    }
    let absolute = outside.join("outside.txt");
    remove_workspace_file(&workspace, absolute.to_str().unwrap().as_bytes()).unwrap_err();
    assert!(checkout.everything() == before);

    // A link itself is a file of the workspace; what it points to stays.
    remove_workspace_file(&workspace, b"link").unwrap();
    remove_workspace_file(&workspace, b"src/a.txt").unwrap();
    remove_workspace_file(&workspace, b"src/gone.txt").unwrap();
    let mut expected = before;
    expected.retain(|name, _| name != b"one/two/src/a.txt" && name != b"one/two/link");
    assert!(checkout.everything() == expected);
}
