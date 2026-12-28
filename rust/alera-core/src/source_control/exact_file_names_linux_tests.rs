//! Cases that need a file on disk whose name is not valid UTF-8. macOS and
//! Windows file systems refuse such a name.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use super::*;

const ODD_TWIN: &[u8] = b"bad\xfe.txt";
const LINES: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";

fn raw(name: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(name))
}

fn text() -> Option<String> {
    Some(GENUINE.to_string())
}

impl Fixture {
    fn remove(&self, name: &[u8]) {
        std::fs::remove_file(self.root.path().join(raw(name))).unwrap();
    }

    fn rename(&self, from: &[u8], to: &[u8]) {
        let root = self.root.path();
        std::fs::rename(root.join(raw(from)), root.join(raw(to))).unwrap();
    }

    fn index_id(&self, name: &[u8]) -> Option<String> {
        self.snapshot().0.remove(name)
    }
}

#[test]
fn a_single_odd_name_is_handled_by_its_exact_bytes() {
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    fixture.write(raw(ODD), LINES);
    let clean = {
        git_stage(workspace.clone(), text()).unwrap();
        assert!(fixture.index_has(ODD));
        assert!(!fixture.index_has(GENUINE.as_bytes()));
        git_unstage(workspace.clone(), text()).unwrap();
        assert!(!fixture.index_has(ODD));
        git_discard(workspace.clone(), text()).unwrap();
        assert_eq!(fixture.on_disk(ODD), None);
        fixture.write(raw(ODD), LINES);
        fixture.commit();
        fixture.snapshot()
    };

    fixture.write(raw(ODD), "changed\n");
    git_stage(workspace.clone(), text()).unwrap();
    assert_ne!(fixture.index_id(ODD), clean.0.get(ODD).cloned());
    git_unstage(workspace.clone(), text()).unwrap();
    assert_eq!(fixture.index_id(ODD), clean.0.get(ODD).cloned());
    git_discard(workspace.clone(), text()).unwrap();
    assert!(fixture.snapshot() == clean);

    fixture.remove(ODD);
    git_stage(workspace.clone(), text()).unwrap();
    assert!(!fixture.index_has(ODD));
    git_unstage(workspace.clone(), text()).unwrap();
    git_discard(workspace, text()).unwrap();
    assert!(fixture.snapshot() == clean);
}

#[test]
fn single_file_actions_refuse_while_two_names_read_the_same() {
    for other in [GENUINE.as_bytes(), ODD_TWIN] {
        // Untracked, modified, deleted, staged and ignored, against another
        // file that is untracked, modified or clean.
        for state in 0..5 {
            for other_state in 0..3 {
                let fixture = Fixture::new();
                if state == 4 {
                    fixture.write(".gitignore", "bad?.txt\n");
                }
                if state == 1 || state == 2 {
                    fixture.write(raw(ODD), LINES);
                }
                if other_state > 0 {
                    fixture.add_index_name(other, "precious\n");
                    commit_index(&fixture.repo());
                    fixture.write(raw(other), "precious\n");
                }
                if state == 1 || state == 2 {
                    fixture.commit();
                }
                match state {
                    2 => fixture.remove(ODD),
                    3 => {
                        fixture.write(raw(ODD), LINES);
                        fixture.add_index_name(ODD, LINES);
                    }
                    _ => fixture.write(raw(ODD), "changed\n"),
                }
                if other_state < 2 {
                    fixture.write(raw(other), "precious work\n");
                }

                fixture.assert_all_refuse(&fixture.workspace(), GENUINE);
            }
        }
    }
}

#[test]
fn whole_actions_reach_every_name_exactly() {
    let names = [
        ODD,
        ODD_TWIN,
        GENUINE.as_bytes(),
        b"normal.txt",
        b"#\xff",
        b"!\xff",
    ];
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    for name in names {
        fixture.write(raw(name), LINES);
    }
    git_stage(workspace.clone(), None).unwrap();
    assert!(names.iter().all(|name| fixture.index_has(name)));
    git_unstage(workspace.clone(), None).unwrap();
    assert_eq!(fixture.snapshot().0.len(), 1);
    git_stage_area(workspace.clone(), GitChangeArea::Untracked, None).unwrap();
    git_unstage_area(workspace.clone(), GitChangeArea::Staged, None).unwrap();
    git_discard_area(workspace.clone(), GitChangeArea::Untracked, None).unwrap();
    assert_eq!(fixture.snapshot().1.len(), 1);
    git_discard(workspace.clone(), None).unwrap();

    for name in names {
        fixture.write(raw(name), LINES);
    }
    fixture.commit();
    let clean = fixture.snapshot();
    for name in names {
        fixture.write(raw(name), "changed\n");
    }
    fixture.remove(ODD_TWIN);
    git_stage_area(workspace.clone(), GitChangeArea::Unstaged, None).unwrap();
    assert!(!fixture.index_has(ODD_TWIN));
    git_unstage(workspace.clone(), None).unwrap();
    assert!(fixture.snapshot().0 == clean.0);
    git_discard_area(workspace, GitChangeArea::Unstaged, None).unwrap();
    assert!(fixture.snapshot() == clean);
}

#[test]
fn names_with_pathspec_characters_stay_exact() {
    for (name, shown) in [(b"#\xff", "#\u{FFFD}"), (b"!\xff", "!\u{FFFD}")] {
        let fixture = Fixture::new();
        let workspace = fixture.workspace();
        fixture.write(raw(name), LINES);
        fixture.commit();
        fixture.write(raw(name), "changed\n");
        fixture.write("normal.txt", "precious\n");
        fixture.write("untracked.txt", "precious\n");

        git_discard(workspace, Some(shown.to_string())).unwrap();
        assert_eq!(fixture.on_disk(name).as_deref(), Some(LINES));
        for other in [&b"normal.txt"[..], b"untracked.txt"] {
            assert_eq!(fixture.on_disk(other).as_deref(), Some("precious\n"));
        }
    }
}

#[test]
fn a_rename_acts_on_both_exact_names_in_one_request() {
    let odd = ("moved\u{FFFD}.txt", &b"moved\xff.txt"[..]);
    for (old, new, shown) in [
        (&b"before.txt"[..], odd.1, odd.0),
        (odd.1, &b"after.txt"[..], odd.0),
        (ODD, odd.1, odd.0),
        (b"before.txt", odd.0.as_bytes(), odd.0),
    ] {
        let fixture = Fixture::new();
        let workspace = fixture.workspace();
        let shown = || Some(shown.to_string());
        fixture.write(raw(old), LINES);
        fixture.commit();
        let clean = fixture.snapshot();
        fixture.rename(old, new);
        let entries = git_status(workspace.clone()).unwrap().entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].status, GitChangeStatus::Renamed);

        git_stage_area(workspace.clone(), GitChangeArea::Unstaged, shown()).unwrap();
        assert!(!fixture.index_has(old) && fixture.index_has(new));
        git_unstage_area(workspace.clone(), GitChangeArea::Staged, shown()).unwrap();
        assert!(fixture.snapshot().0 == clean.0);
        git_discard_area(workspace, GitChangeArea::Unstaged, shown()).unwrap();
        assert!(fixture.snapshot() == clean);
    }
}

#[test]
fn a_refused_rename_keeps_both_names() {
    let fixture = Fixture::new();
    fixture.write("before.txt", LINES);
    fixture.commit();
    fixture.rename(b"before.txt", ODD);
    fixture.write(GENUINE, "precious\n");

    fixture.assert_all_refuse(&fixture.workspace(), GENUINE);
}

#[test]
fn folders_are_matched_by_their_exact_names() {
    let shown = "dir\u{FFFD}";
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    fixture.write(raw(b"dir\xff/inside.txt"), LINES);
    git_stage(workspace.clone(), Some(shown.to_string())).unwrap();
    assert!(fixture.index_has(b"dir\xff/inside.txt"));
    git_unstage(workspace.clone(), Some(shown.to_string())).unwrap();
    assert!(!fixture.index_has(b"dir\xff/inside.txt"));

    fixture.write(format!("{shown}/other.txt"), "precious\n");
    fixture.assert_all_refuse(&workspace, shown);

    // Only one of the two folders has a file of this name.
    git_discard(workspace, Some(format!("{shown}/inside.txt"))).unwrap();
    assert_eq!(fixture.on_disk(b"dir\xff/inside.txt"), None);
    let other = format!("{shown}/other.txt");
    assert_eq!(
        fixture.on_disk(other.as_bytes()).as_deref(),
        Some("precious\n")
    );
}

#[test]
fn a_normal_folder_reaches_the_odd_names_inside_it() {
    let inside = [&b"docs/bad\xff.txt"[..], b"docs/bad\xfe.txt", b"docs/a.txt"];
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    let docs = || Some("docs".to_string());
    for name in inside {
        fixture.write(raw(name), LINES);
    }
    fixture.write(raw(ODD), "precious\n");
    fixture.write("docs2/a.txt", "precious\n");

    git_stage(workspace.clone(), docs()).unwrap();
    assert!(inside.iter().all(|name| fixture.index_has(name)));
    assert_eq!(fixture.snapshot().0.len(), inside.len() + 1);
    git_unstage_area(workspace.clone(), GitChangeArea::Staged, docs()).unwrap();
    assert_eq!(fixture.snapshot().0.len(), 1);
    git_discard_area(workspace, GitChangeArea::Untracked, docs()).unwrap();
    assert!(inside.iter().all(|name| fixture.on_disk(name).is_none()));
    assert_eq!(fixture.on_disk(ODD).as_deref(), Some("precious\n"));
    assert_eq!(
        fixture.on_disk(b"docs2/a.txt").as_deref(),
        Some("precious\n")
    );
}

#[test]
fn a_subfolder_workspace_ignores_names_outside_it() {
    let fixture = Fixture::new();
    fixture.write("nested/a.txt", "a\n");
    fixture.write(GENUINE, "precious\n");
    fixture.write(raw(b"nested/bad\xff.txt"), LINES);
    let nested = fixture.root.path().join("nested");
    let nested = nested.to_str().unwrap().to_string();

    git_stage(nested.clone(), text()).unwrap();
    assert!(fixture.index_has(b"nested/bad\xff.txt"));
    git_unstage(nested.clone(), None).unwrap();
    assert!(!fixture.index_has(b"nested/bad\xff.txt"));
    git_discard(nested.clone(), text()).unwrap();
    assert_eq!(fixture.on_disk(b"nested/bad\xff.txt"), None);
    assert_eq!(
        fixture.on_disk(GENUINE.as_bytes()).as_deref(),
        Some("precious\n")
    );

    fixture.write(raw(b"nested/bad\xff.txt"), LINES);
    fixture.write(format!("nested/{GENUINE}"), "precious\n");
    fixture.assert_all_refuse(&nested, GENUINE);
}

#[test]
fn a_workspace_whose_real_folder_has_an_odd_name_keeps_to_that_folder() {
    let odd = &b"work\xff/a.txt"[..];
    let twin = "work\u{FFFD}/a.txt";
    let fixture = Fixture::new();
    fixture.write(raw(odd), LINES);
    fixture.write(twin, LINES);
    fixture.commit();
    let link = tempfile::tempdir().unwrap();
    let workspace = link.path().join("link");
    std::os::unix::fs::symlink(fixture.root.path().join(raw(b"work\xff")), &workspace).unwrap();
    let workspace = workspace.to_str().unwrap().to_string();
    fixture.write(raw(odd), "changed\n");
    fixture.write(twin, "precious\n");

    assert_eq!(git_status(workspace.clone()).unwrap().entries.len(), 1);
    git_discard(workspace.clone(), None).unwrap();
    assert_eq!(fixture.on_disk(odd).as_deref(), Some(LINES));
    assert_eq!(
        fixture.on_disk(twin.as_bytes()).as_deref(),
        Some("precious\n")
    );
    let error = git_stash(workspace.clone()).unwrap_err();
    assert_eq!(error.kind, GitErrorKind::WorkspaceScope);
    git_stage(fixture.workspace(), None).unwrap();
    let error = git_commit(workspace, "message".to_string()).unwrap_err();
    assert_eq!(error.kind, GitErrorKind::WorkspaceScope);
}

#[test]
fn a_submodule_with_an_odd_path_is_staged_exactly_and_never_discarded() {
    let path = &b"sub\xff"[..];
    let shown = "sub\u{FFFD}";
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    let child_root = fixture.root.path().join(raw(path));
    let child = init_repository(&child_root);
    std::fs::write(child_root.join("inner.txt"), "one\n").unwrap();
    let first = commit_index(&child);
    std::fs::write(
        fixture.root.path().join(".gitmodules"),
        [
            &b"[submodule \"odd\"]\n\tpath = "[..],
            path,
            b"\n\turl = ./odd\n",
        ]
        .concat(),
    )
    .unwrap();
    let parent = fixture.repo();
    let mut index = parent.index().unwrap();
    index.add_path(raw(path)).unwrap();
    index.add_path(Path::new(".gitmodules")).unwrap();
    index.write().unwrap();
    commit_index(&parent);
    std::fs::write(child_root.join("inner.txt"), "precious\n").unwrap();
    let mut child_index = child.index().unwrap();
    child_index.add_path(Path::new("inner.txt")).unwrap();
    child_index.write().unwrap();
    let second = commit_index(&child);
    fixture.write("normal.txt", "changed\n");

    let entries = git_status(workspace.clone()).unwrap().entries;
    let entry = entries.iter().find(|entry| entry.path == shown).unwrap();
    let submodule = entry.submodule.as_ref().unwrap();
    assert!(submodule.commit_changed && !submodule.inspectable);

    let before = fixture.snapshot();
    let error = git_discard(workspace.clone(), Some(shown.to_string())).unwrap_err();
    assert!(error.context.contains(shown));
    assert!(fixture.snapshot() == before);
    let error = git_discard(workspace.clone(), None).unwrap_err();
    assert!(error.context.contains(shown), "{}", error.context);
    assert_eq!(fixture.on_disk(b"normal.txt").as_deref(), Some("normal\n"));
    assert_eq!(child.head().unwrap().target(), Some(second));
    assert_eq!(
        std::fs::read_to_string(child_root.join("inner.txt")).unwrap(),
        "precious\n"
    );

    git_stage(workspace.clone(), Some(shown.to_string())).unwrap();
    assert!(fixture
        .index_id(path)
        .unwrap()
        .ends_with(&second.to_string()));
    git_unstage(workspace, Some(shown.to_string())).unwrap();
    assert!(fixture
        .index_id(path)
        .unwrap()
        .ends_with(&first.to_string()));
}

#[test]
fn a_selected_commit_takes_the_exact_name_or_refuses() {
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    let commit = |snapshot| {
        git_commit_selected(
            fixture.workspace(),
            snapshot,
            vec![GENUINE.to_string()],
            "selected".to_string(),
        )
    };
    fixture.write(raw(ODD), LINES);
    commit(git_workspace_comparison(workspace.clone(), None).unwrap()).unwrap();
    let head = fixture.repo().head().unwrap().peel_to_tree().unwrap().id();
    let tree = fixture.repo().find_tree(head).unwrap().len();
    assert_eq!(tree, 2);
    assert!(fixture.index_has(ODD));
    assert!(git_status(workspace.clone()).unwrap().entries.is_empty());

    fixture.write(raw(ODD), "changed\n");
    fixture.write(GENUINE, "another file\n");
    let before = fixture.snapshot();
    let error = commit(git_workspace_comparison(workspace, None).unwrap()).unwrap_err();
    assert!(error.context.contains(GENUINE));
    assert!(fixture.snapshot() == before);
    let after = fixture.repo().head().unwrap().peel_to_tree().unwrap().id();
    assert_eq!(after, head);
}
