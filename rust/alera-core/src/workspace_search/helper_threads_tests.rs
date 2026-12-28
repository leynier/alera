use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use tempfile::{tempdir, TempDir};

use super::compile::{compile_search, CompiledSearch};
use super::engine::{run_search_with, FILES_BEFORE_HELPERS};
use super::file_matches::{
    clamp_line_context, Candidate, FileScan, FileSearcher, READ_CHUNK_BYTES,
};
use super::helper_threads::{helper_threads_for, HelperLimit, READ_AHEAD_FILES};
use super::*;

const HELPERS: usize = 3;

fn compiled(root: &Path, query: &str, max_results: u32) -> CompiledSearch {
    compile_search(&WorkspaceSearchOptions {
        workspace_path: root.to_string_lossy().to_string(),
        query: query.to_string(),
        case_sensitive: true,
        whole_word: false,
        use_regex: false,
        include_pattern: None,
        exclude_pattern: None,
        include_ignored: false,
        max_results: Some(max_results),
    })
    .unwrap()
}

/// `files` files in folders of 50, each with the content for its number.
fn workspace(files: usize, content: impl Fn(usize) -> String) -> TempDir {
    let dir = tempdir().unwrap();
    for file in 0..files {
        let folder = dir.path().join(format!("folder{}", file / 50));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("file{file}.txt")), content(file)).unwrap();
    }
    dir
}

fn search(root: &Path, max_results: u32, helpers: usize) -> WorkspaceSearchResult {
    let limit = HelperLimit::new(helpers);
    let result = run_search_with(
        &compiled(root, "needle", max_results),
        false,
        None,
        &limit,
        |_| {},
    )
    .unwrap();
    assert_eq!(limit.running(), 0);
    result
}

#[test]
fn helpers_return_the_result_of_one_thread_in_walk_order() {
    let dir = workspace(700, |file| match file % 7 {
        0 => "needle and needle\nneedle".to_string(),
        1 => "needle\n".repeat(120),
        2 => "needle\0".to_string(),
        3 => format!("{}needle{}", "ñ".repeat(600), "é".repeat(600)),
        _ => "nothing\n".to_string(),
    });
    for max_results in [1, 2, 3, 10, 101, 1999, 2000] {
        let one = format!("{:?}", search(dir.path(), max_results, 0));
        for _ in 0..5 {
            let several = format!("{:?}", search(dir.path(), max_results, HELPERS));
            assert_eq!(one, several, "limit {max_results}");
        }
    }
}

#[test]
fn truncation_depends_on_what_follows_the_last_match() {
    let truncated = |content: &str, max_results| {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("only.txt"), content).unwrap();
        let result = search(dir.path(), max_results, 0);
        (result.total_matches, result.truncated)
    };
    assert_eq!(truncated("needle\nneedle", 2), (2, false));
    assert_eq!(truncated("needle\nneedle\n", 2), (2, false));
    assert_eq!(truncated("needle\nneedle\nlast", 2), (2, true));
    assert_eq!(truncated("needle needle needle", 2), (2, true));
    assert_eq!(truncated(&"needle\n".repeat(100), 2000), (100, false));
    assert_eq!(truncated(&"needle\n".repeat(101), 2000), (100, true));

    for helpers in [0, HELPERS] {
        let dir = workspace(100, |_| "needle\n".to_string());
        let all = search(dir.path(), 100, helpers);
        assert_eq!((all.total_matches, all.truncated), (100, false));
        let one_less = search(dir.path(), 99, helpers);
        assert_eq!((one_less.total_matches, one_less.truncated), (99, true));
    }
}

#[test]
fn common_word_reads_a_bounded_number_of_files_ahead() {
    let dir = workspace(1500, |_| "needle\n".to_string());
    for max_results in [40, 300] {
        let read = AtomicUsize::new(0);
        run_search_with(
            &compiled(dir.path(), "needle", max_results),
            false,
            None,
            &HelperLimit::new(HELPERS),
            |_| {
                read.fetch_add(1, Ordering::Relaxed);
            },
        )
        .unwrap();
        // One file in work on each other thread when the last match is found.
        assert!(read.into_inner() <= max_results as usize + HELPERS);
    }
}

#[test]
fn slow_file_stops_the_read_ahead_at_its_limit() {
    let dir = workspace(1500, |_| "nothing\n".to_string());
    let read = AtomicUsize::new(0);
    let while_slow = AtomicUsize::new(0);
    run_search_with(
        &compiled(dir.path(), "needle", 10),
        false,
        None,
        &HelperLimit::new(HELPERS),
        |_| {
            if read.fetch_add(1, Ordering::Relaxed) == FILES_BEFORE_HELPERS {
                thread::sleep(Duration::from_millis(300));
                while_slow.store(read.load(Ordering::Relaxed), Ordering::Relaxed);
            }
        },
    )
    .unwrap();
    assert_eq!(read.into_inner(), 1500);
    assert!(while_slow.into_inner() <= FILES_BEFORE_HELPERS + READ_AHEAD_FILES);
}

#[test]
fn cancelled_search_leaves_no_helper_behind() {
    let dir = workspace(600, |_| "nothing\n".to_string());
    for cancel_at in [0, 1, FILES_BEFORE_HELPERS, 100, 599] {
        let limit = HelperLimit::new(HELPERS);
        let cancelled = AtomicBool::new(false);
        let read = AtomicUsize::new(0);
        let error = run_search_with(
            &compiled(dir.path(), "needle", 10),
            false,
            Some(&cancelled),
            &limit,
            |_| {
                if read.fetch_add(1, Ordering::Relaxed) == cancel_at {
                    cancelled.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, WorkspaceSearchErrorKind::Cancelled);
        assert_eq!(limit.running(), 0);
        assert!(read.into_inner() <= cancel_at + 1 + HELPERS);
    }
}

#[test]
fn cancelled_search_does_not_read_the_rest_of_a_large_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("large.txt");
    fs::write(&path, "x".repeat(MAX_TEXT_FILE_BYTES as usize)).unwrap();
    let compiled = compiled(dir.path(), "needle", 10);
    let cancelled = AtomicBool::new(false);
    let scan = FileScan {
        compiled: &compiled,
        omit_lines: false,
        cancellation: Some(&cancelled),
        ended: &AtomicBool::new(false),
        observe: &|_: &str| cancelled.store(true, Ordering::Relaxed),
    };
    let mut searcher = FileSearcher::new(&scan);
    let file = Candidate {
        path: compiled.root.join("large.txt"),
        relative_path: "large.txt".to_string(),
        entry: 1,
    };
    assert!(searcher.search(&file, 10).is_err());
    assert!(searcher.bytes_read <= READ_CHUNK_BYTES as u64);
}

#[test]
fn panic_in_any_thread_becomes_an_error() {
    let dir = workspace(300, |_| "nothing\n".to_string());
    for file in [0, 100, 299] {
        let limit = HelperLimit::new(HELPERS);
        let name = format!("/file{file}.txt");
        let error = run_search_with(
            &compiled(dir.path(), "needle", 10),
            false,
            None,
            &limit,
            |path| assert!(!path.ends_with(&name)),
        )
        .unwrap_err();
        assert_eq!(error.kind, WorkspaceSearchErrorKind::Io);
        assert_eq!(limit.running(), 0);
    }
}

#[test]
fn file_that_failed_ahead_of_its_turn_is_searched_again() {
    let dir = workspace(300, |_| "needle\n".to_string());
    let read = AtomicUsize::new(0);
    let limit = HelperLimit::new(HELPERS);
    let result = run_search_with(
        &compiled(dir.path(), "needle", 2000),
        false,
        None,
        &limit,
        |_| assert_ne!(read.fetch_add(1, Ordering::Relaxed), 200),
    )
    .unwrap();
    let one = search(dir.path(), 2000, 0);
    assert_eq!(format!("{result:?}"), format!("{one:?}"));
}

#[test]
fn searches_at_the_same_time_share_the_helpers() {
    let dir = workspace(600, |_| "nothing\n".to_string());
    let limit = HelperLimit::new(2);
    let most = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                run_search_with(
                    &compiled(dir.path(), "needle", 10),
                    false,
                    None,
                    &limit,
                    |_| {
                        most.fetch_max(limit.running(), Ordering::Relaxed);
                        thread::yield_now();
                    },
                )
                .unwrap()
            });
        }
    });
    assert!((1..=2).contains(&most.into_inner()));
    assert_eq!(limit.running(), 0);
}

#[test]
fn small_folder_uses_no_helper() {
    let dir = workspace(FILES_BEFORE_HELPERS - 1, |_| "needle\n".to_string());
    let limit = HelperLimit::new(HELPERS);
    run_search_with(
        &compiled(dir.path(), "needle", 2000),
        false,
        None,
        &limit,
        |_| assert_eq!(limit.running(), 0),
    )
    .unwrap();
}

#[test]
fn almost_full_result_starts_no_helper() {
    let dir = workspace(200, |_| "needle\n".repeat(60));
    let limit = HelperLimit::new(HELPERS);
    let result = run_search_with(
        &compiled(dir.path(), "needle", 2000),
        false,
        None,
        &limit,
        |_| assert_eq!(limit.running(), 0),
    )
    .unwrap();
    assert_eq!((result.total_matches, result.truncated), (2000, true));
}

#[test]
fn helpers_leave_half_of_the_processors_free() {
    let helpers = [1, 2, 3, 4, 6, 8, 16, 64].map(helper_threads_for);
    assert_eq!(helpers, [0, 0, 0, 1, 2, 3, 3, 3]);
}

#[test]
fn long_line_is_cut_around_the_match() {
    let line = format!("{}needle{}", "ñ".repeat(600), "é".repeat(600));
    let start = "ñ".len() * 600;
    let preview = clamp_line_context(&line, start, start + 6);
    let expected = format!("…{}needle{}…", "ñ".repeat(247), "é".repeat(247));
    assert_eq!(preview.line_content, expected);
    assert_eq!(preview.display_column, Some(249));
    assert_eq!(preview.display_match_length, Some(6));

    let at_end = clamp_line_context(&line, line.len() - 2, line.len());
    assert_eq!(at_end.line_content, format!("…{}", "é".repeat(500)));
    assert_eq!(at_end.display_column, Some(501));
}
