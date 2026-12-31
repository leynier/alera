import 'dart:typed_data';

import 'package:alera/src/shared/infra/git/git_workspace_comparison.dart';

import 'package:alera/src/shared/infra/git/git_worktree_entry.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:alera/src/shared/infra/git/git_remote.dart';

/// Injectable boundary for git operations. Mirrors the raw git plumbing only;
/// orchestration (paths, slugs, persistence, reconciliation) lives in the
/// feature services that depend on this.
///
/// Methods complete normally on success and throw a `GitException` subtype on
/// failure. The production implementation (`RustGitBackend`) is backed by Rust
/// (libgit2 for local operations, the `git` CLI for clone) through
/// flutter_rust_bridge; tests use an in-memory fake.
abstract interface class GitBackend {
  Future<String> workspaceDefaultBranch(String path);

  Future<GitWorkspaceComparison> workspaceComparison(
    String path, {
    String? baseRef,
  });
  Future<GitDiffResult> workspaceComparisonDiff(
    String path,
    GitWorkspaceComparison snapshot,
    String filePath,
  );
  Future<String> commitSelected(
    String path,
    GitWorkspaceComparison snapshot,
    List<String> filePaths,
    String message,
  );

  /// Whether [path] resolves to a git repository work tree.
  Future<bool> isGitRepository(String path);

  /// Local and remote-tracking branch short names, sorted and de-duplicated.
  Future<List<String>> listBranches(String path);

  /// The current branch short name, or `HEAD` when detached.
  Future<String> currentBranch(String path);

  Future<String> defaultBranch(String path);

  /// Creates [branch] at the current HEAD and makes it the active branch for
  /// this checkout without changing the index or working tree. When
  /// [expectedHead] or [expectedOid] is set, HEAD must still match that branch
  /// and commit.
  Future<void> createAndCheckoutBranch({
    required String path,
    required String branch,
    String? expectedHead,
    String? expectedOid,
  });

  /// Moves [branch] to the commit named by [targetRef] without checking it out
  /// or changing the index or working tree. [branch] must not be HEAD. When
  /// [expectedOid] is set, [branch] must still point at that commit.
  Future<void> resetBranchToRef({
    required String path,
    required String branch,
    required String targetRef,
    String? expectedOid,
  });

  /// Checks out [branch] in the worktree at [path].
  ///
  /// Local branches switch in place. A remote-tracking name such as
  /// `origin/feature` creates a local `feature` branch that tracks it when that
  /// local name does not already exist. Local changes that would be overwritten
  /// are rejected.
  Future<void> checkoutBranch({required String path, required String branch});

  /// Whether a local branch named [branch] exists in [repoPath].
  Future<bool> branchExists(String repoPath, String branch);

  /// Whether [descendantRef] contains [ancestorRef] in its commit ancestry.
  /// Both refs may be local branches, remote-tracking branches, tags, or OIDs.
  Future<bool> isAncestor({
    required String path,
    required String ancestorRef,
    required String descendantRef,
  });

  /// Whether [name] is a valid git branch name.
  Future<bool> isValidBranchName(String name);

  /// Adds a linked worktree at [path] for [targetBranch]. By default the target
  /// branch is created from [sourceBranch]; when [reuseExistingBranch] is true
  /// the target must already exist locally.
  Future<void> createWorktree({
    required String repoPath,
    required String targetBranch,
    required String path,
    required String sourceBranch,
    bool reuseExistingBranch = false,
  });

  /// Refreshes [sourceBranch] before it is used as a linked-workspace source.
  Future<void> refreshSourceBranch({
    required String repoPath,
    required String sourceBranch,
  });

  /// Removes the worktree whose checkout lives at [path], deleting its working
  /// tree files when [force] is set.
  Future<void> removeWorktree({
    required String repoPath,
    required String path,
    bool force = true,
  });

  /// Deletes the local branch [branch].
  Future<void> deleteBranch({
    required String repoPath,
    required String branch,
    bool force = true,
  });

  /// The main work tree plus every linked worktree, with each entry's branch.
  Future<List<GitWorktreeEntry>> listWorktrees(String repoPath);

  /// The repository's configured remotes with their fetch URLs. Used to detect
  /// the git hosting provider (GitHub, Azure DevOps, ...) from the remote
  /// identity of the repository containing [path].
  Future<List<GitRemote>> listRemotes(String path);

  /// Clones [url] into [destinationPath] using the system `git` CLI so the
  /// user's credential helper authenticates private remotes.
  Future<void> clone({required String url, required String destinationPath});

  /// Lists changed files in the working tree split by Git area.
  Future<GitStatusResult> status(String path);

  /// Compact file and ancestor status projection for the workspace explorer.
  Future<GitExplorerStatusSnapshot> explorerStatusSnapshot(String path);

  /// Lists changed entries for a single workspace-relative file.
  Future<GitStatusResult> statusForPath({
    required String path,
    required String filePath,
  });

  /// Loads one level of read-only changes from a configured submodule.
  Future<GitStatusResult> submoduleStatus({
    required String path,
    required String submodulePath,
    required GitChangeArea area,
  });

  /// Loads a read-only diff for [filePath] in [area].
  Future<GitDiffResult> diff({
    required String path,
    required String filePath,
    required GitChangeArea area,
  });

  /// Loads a combined read-only diff for all changed files, or a single file
  /// when [filePath] is provided.
  Future<GitDiffResult> diffAll({required String path, String? filePath});

  /// Immutable unified patch used as the source for a reading diff. Passing a
  /// commit selects a commit diff; [area] selects one worktree area; omitting
  /// both combines the visible working-tree changes.
  Future<Uint8List> readingDiffPatch({
    required String path,
    String? filePath,
    String? oldPath,
    GitChangeArea? area,
    String? commitOid,
    String? parentOid,
    String? baseRef,
  });

  /// Raw bytes of one side of a diffed file for binary previews (images).
  /// Pass [area] for worktree diffs or [commitOid]/[parentOid] for commit
  /// diffs. Returns null when that side does not exist (added or deleted
  /// files) or exceeds the preview size cap.
  Future<Uint8List?> diffBlobBytes({
    required String path,
    required String filePath,
    String? oldPath,
    GitChangeArea? area,
    String? commitOid,
    String? parentOid,
    required bool oldSide,
  });

  /// Loads commit history for the repository containing [path].
  Future<GitHistoryResult> history(String path, {int? limit, String? baseRef});

  /// Lists files changed by [commitId] compared with its first parent.
  Future<GitCommitCompareResult> commitCompare({
    required String path,
    required String commitId,
  });

  /// Loads a read-only diff for [commitOid] compared with [parentOid], or the
  /// root empty tree when [parentOid] is null. When [filePath] is omitted, all
  /// files changed by the commit are returned as a combined diff.
  Future<GitDiffResult> commitDiff({
    required String path,
    required String commitOid,
    String? parentOid,
    String? filePath,
    String? oldPath,
  });

  /// Commits and tree-to-tree patch from merge-base([baseRef], [headRef]) to
  /// [headRef]. When [headRef] is omitted, HEAD is used. This supports both AI
  /// pull-request text generation and exact hosted pull-request ranges.
  Future<GitRangeContext> rangeContext(
    String path, {
    required String baseRef,
    int commitLimit = 40,
    String? headRef,
  });

  /// Branch/upstream/divergence information for the repository containing
  /// [path].
  Future<GitRepositoryState> repositoryState(String path);

  /// Stages all visible changes under [path], or a single workspace-relative
  /// [filePath] when provided.
  Future<void> stage({required String path, String? filePath});

  /// Stages visible changes in [area], optionally limited to a workspace
  /// relative file or directory [filePath].
  Future<void> stageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  });

  /// Removes all visible staged changes under [path] from the index, or a
  /// single workspace-relative [filePath] when provided.
  Future<void> unstage({required String path, String? filePath});

  /// Removes visible changes in [area] from the index, optionally limited to a
  /// workspace relative file or directory [filePath].
  Future<void> unstageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  });

  /// Discards unstaged/untracked changes under [path], or a single
  /// workspace-relative [filePath] when provided.
  Future<void> discard({required String path, String? filePath});

  /// Discards visible changes in [area], optionally limited to a workspace
  /// relative file or directory [filePath].
  Future<void> discardArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  });

  /// Creates a commit from the currently staged index.
  Future<String> commit({required String path, required String message});

  /// Amends the current HEAD commit using the currently staged index.
  Future<String> amendCommit({required String path, required String message});

  Future<void> fetch(String path);

  /// Fetches the exact base and head objects for a hosted review and returns
  /// immutable commit IDs for local range resolution.
  Future<GitHostedReviewRange> fetchHostedReviewRange({
    required String path,
    required String remote,
    required String baseBranch,
    required String headSha,
    String? headRemote,
    String? comparisonBaseSha,
    String? mergeCommitSha,
    String? reviewRef,
  });

  /// Promotes fetched objects after the hosted-review tab is persisted.
  Future<void> persistHostedReviewRange({
    required String path,
    required String retentionId,
  });

  /// Releases the exact objects retained while a hosted-review tab was open.
  Future<void> releaseHostedReviewRange({
    required String path,
    required String retentionId,
  });

  Future<void> pull(String path);

  Future<void> push(String path);

  Future<List<GitStashEntry>> listStashes(String path);

  /// Stashes tracked changes for the repository containing [path].
  Future<void> stash(String path);

  /// Pops the stash [stashOid], also when it is not at [stashIndex] any more:
  /// every checkout of the repository can change the list after it was read. An
  /// older runtime knows only the place.
  Future<void> stashPop({
    required String path,
    required int stashIndex,
    required String stashOid,
  });
}
