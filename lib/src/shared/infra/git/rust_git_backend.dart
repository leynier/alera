import 'dart:convert';

import 'package:alera/src/rust/api/git/network_progress.dart' as network_rust;
import 'package:alera/src/shared/infra/git/git_network_progress.dart';
import 'package:alera/src/rust/api/git/workspace_comparison.dart'
    as comparison_rust;
import 'package:alera/src/shared/infra/git/git_workspace_comparison.dart';

import 'dart:typed_data';

import 'package:alera/src/rust/api/git.dart' as rust;
import 'package:alera/src/rust/api/git/git_branch.dart' as rust_branch;
import 'package:alera/src/rust/api/git/git_hosted_review.dart'
    as hosted_review_rust;
import 'package:alera/src/rust/api/git_diff_blob.dart' as rust_blob;
import 'package:alera/src/rust/api/git_explorer_status.dart' as explorer_rust;
import 'package:alera/src/rust/api/reading_diff.dart' as rust_reading_diff;
import 'package:alera/src/shared/infra/git/git_backend.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:alera/src/shared/infra/git/git_remote.dart';
import 'package:alera/src/shared/infra/git/git_worktree_entry.dart';

part 'rust_git_backend_enum_mappers.dart';
part 'rust_git_backend_hosted_review.dart';
part 'rust_git_backend_workspace.dart';
part 'rust_git_network_progress.dart';

/// Rust-backed [GitBackend] translating bridge values into domain values.
class const RustGitBackend()
    with
        _RustGitBackendHostedReview,
        _RustGitBackendWorkspace,
        _RustGitNetworkProgress
    implements GitBackend {
  @override
  Future<bool> isGitRepository(String path) =>
      _guard(() => rust.isGitRepository(path: path));

  @override
  Future<List<String>> listBranches(String path) =>
      _guard(() => rust_branch.listBranches(path: path));

  @override
  Future<String> currentBranch(String path) =>
      _guard(() => rust_branch.currentBranch(path: path));

  @override
  Future<String> defaultBranch(String path) =>
      _guard(() => rust_branch.defaultBranch(path: path));

  @override
  Future<void> createAndCheckoutBranch({
    required String path,
    required String branch,
    String? expectedHead,
    String? expectedOid,
  }) => _guard(
    () => rust_branch.createAndCheckoutBranch(
      path: path,
      branch: branch,
      expectedHead: expectedHead,
      expectedOid: expectedOid,
    ),
  );

  @override
  Future<void> resetBranchToRef({
    required String path,
    required String branch,
    required String targetRef,
    String? expectedOid,
  }) => _guard(
    () => rust_branch.resetBranchToRef(
      path: path,
      branch: branch,
      targetRef: targetRef,
      expectedOid: expectedOid,
    ),
  );

  @override
  Future<void> checkoutBranch({required String path, required String branch}) =>
      _guard(() => rust_branch.checkoutBranch(path: path, branch: branch));

  @override
  Future<bool> branchExists(String repoPath, String branch) => _guard(
    () => rust_branch.branchExists(repoPath: repoPath, branch: branch),
  );

  @override
  Future<bool> isAncestor({
    required String path,
    required String ancestorRef,
    required String descendantRef,
  }) => _guard(
    () => rust.isAncestor(
      path: path,
      ancestorRef: ancestorRef,
      descendantRef: descendantRef,
    ),
  );

  @override
  Future<bool> isValidBranchName(String name) =>
      _guard(() => rust_branch.isValidBranchName(name: name));

  @override
  Future<void> createWorktree({
    required String repoPath,
    required String targetBranch,
    required String path,
    required String sourceBranch,
    bool reuseExistingBranch = false,
  }) => _guard(
    () => rust.createWorktree(
      repoPath: repoPath,
      targetBranch: targetBranch,
      path: path,
      sourceBranch: sourceBranch,
      reuseExistingBranch: reuseExistingBranch,
    ),
  );

  @override
  Future<void> refreshSourceBranch({
    required String repoPath,
    required String sourceBranch,
  }) => _guard(
    () => rust_branch.refreshSourceBranch(
      repoPath: repoPath,
      sourceBranch: sourceBranch,
    ),
  );

  @override
  Future<void> removeWorktree({
    required String repoPath,
    required String path,
    bool force = true,
  }) => _guard(
    () => rust.removeWorktree(repoPath: repoPath, path: path, force: force),
  );

  @override
  Future<void> deleteBranch({
    required String repoPath,
    required String branch,
    bool force = true,
  }) => _guard(
    () => rust.deleteBranch(repoPath: repoPath, branch: branch, force: force),
  );

  @override
  Future<List<GitWorktreeEntry>> listWorktrees(String repoPath) =>
      _guard(() async {
        final entries = await rust.listWorktrees(repoPath: repoPath);
        return entries
            .map(
              (entry) =>
                  GitWorktreeEntry(path: entry.path, branch: entry.branch),
            )
            .toList(growable: false);
      });

  @override
  Future<List<GitRemote>> listRemotes(String path) => _guard(() async {
    final remotes = await rust.listRemotes(path: path);
    return remotes
        .map((remote) => GitRemote(name: remote.name, url: remote.url))
        .toList(growable: false);
  });

  @override
  Future<void> clone({required String url, required String destinationPath}) =>
      _guard(
        () => rust.cloneRepository(url: url, destinationPath: destinationPath),
      );

  @override
  Future<GitStatusResult> status(String path) => _guard(() async {
    final result = await rust.gitStatus(path: path);
    return _toStatusResult(result);
  });

  @override
  Future<GitExplorerStatusSnapshot> explorerStatusSnapshot(String path) =>
      _guard(
        () async => _toExplorerStatusSnapshot(
          await explorer_rust.gitExplorerStatusSnapshot(path: path),
        ),
      );

  @override
  Future<GitStatusResult> statusForPath({
    required String path,
    required String filePath,
  }) => _guard(() async {
    final result = await rust.gitStatusForPath(path: path, filePath: filePath);
    return _toStatusResult(result);
  });

  @override
  Future<GitStatusResult> submoduleStatus({
    required String path,
    required String submodulePath,
    required GitChangeArea area,
  }) => _guard(() async {
    final result = await rust.gitSubmoduleStatus(
      path: path,
      submodulePath: submodulePath,
      area: _toRustArea(area),
    );
    return _toStatusResult(result);
  });

  @override
  Future<GitDiffResult> diff({
    required String path,
    required String filePath,
    required GitChangeArea area,
  }) => _guard(() async {
    final result = await rust.gitDiff(
      path: path,
      filePath: filePath,
      area: _toRustArea(area),
    );
    return _toDiffResult(result);
  });

  @override
  Future<GitDiffResult> diffAll({required String path, String? filePath}) =>
      _guard(() async {
        final result = await rust.gitDiffAll(path: path, filePath: filePath);
        return _toDiffResult(result);
      });

  @override
  Future<Uint8List> readingDiffPatch({
    required String path,
    String? filePath,
    String? oldPath,
    GitChangeArea? area,
    String? commitOid,
    String? parentOid,
    String? baseRef,
  }) => _guard(
    () => rust_reading_diff.gitReadingDiffPatch(
      path: path,
      filePath: filePath,
      oldPath: oldPath,
      area: area == null ? null : _toRustArea(area),
      commitOid: commitOid,
      parentOid: parentOid,
      baseRef: baseRef,
    ),
  );

  @override
  Future<Uint8List?> diffBlobBytes({
    required String path,
    required String filePath,
    String? oldPath,
    GitChangeArea? area,
    String? commitOid,
    String? parentOid,
    required bool oldSide,
  }) => _guard(
    () => rust_blob.gitDiffBlobBytes(
      path: path,
      filePath: filePath,
      oldPath: oldPath,
      area: area == null ? null : _toRustArea(area),
      commitOid: commitOid,
      parentOid: parentOid,
      oldSide: oldSide,
    ),
  );

  @override
  Future<GitHistoryResult> history(
    String path, {
    int? limit,
    String? baseRef,
  }) => _guard(() async {
    final result = await rust.gitHistory(
      path: path,
      limit: limit,
      baseRef: baseRef,
    );
    return _toHistoryResult(result);
  });

  @override
  Future<GitCommitCompareResult> commitCompare({
    required String path,
    required String commitId,
  }) => _guard(() async {
    final result = await rust.gitCommitCompare(path: path, commitId: commitId);
    return _toCommitCompareResult(result);
  });

  @override
  Future<GitDiffResult> commitDiff({
    required String path,
    required String commitOid,
    String? parentOid,
    String? filePath,
    String? oldPath,
  }) => _guard(() async {
    final result = await rust.gitCommitDiff(
      path: path,
      commitOid: commitOid,
      parentOid: parentOid,
      filePath: filePath,
      oldPath: oldPath,
    );
    return _toDiffResult(result, sourceLabel: 'Commit');
  });

  @override
  Future<GitRangeContext> rangeContext(
    String path, {
    required String baseRef,
    int commitLimit = 40,
    String? headRef,
  }) => _guard(() async {
    final result = await rust.gitRangeContext(
      path: path,
      baseRef: baseRef,
      commitLimit: commitLimit,
      headRef: headRef,
    );
    return GitRangeContext(
      baseRef: result.baseRef,
      headOid: result.headOid,
      headBranch: result.headBranch,
      mergeBase: result.mergeBase,
      commits: result.commits
          .map(
            (commit) => GitRangeCommit(
              oid: commit.oid,
              subject: commit.subject,
              message: commit.message,
            ),
          )
          .toList(growable: false),
      files: result.files
          .map(
            (file) => GitRangeFile(
              path: file.path,
              status: _toStatus(file.status),
              added: file.added?.toInt(),
              removed: file.removed?.toInt(),
            ),
          )
          .toList(growable: false),
      patch: result.patch,
    );
  });

  @override
  Future<GitRepositoryState> repositoryState(String path) => _guard(() async {
    final state = await rust.gitRepositoryState(path: path);
    return GitRepositoryState(
      branch: state.branch,
      upstream: state.upstream,
      ahead: state.ahead,
      behind: state.behind,
      hasConflicts: state.hasConflicts,
      headMessage: state.headMessage,
    );
  });

  @override
  Future<void> stage({required String path, String? filePath}) =>
      _guard(() => rust.gitStage(path: path, filePath: filePath));

  @override
  Future<void> stageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) => _guard(
    () => rust.gitStageArea(
      path: path,
      area: _toRustArea(area),
      filePath: filePath,
    ),
  );

  @override
  Future<void> unstage({required String path, String? filePath}) =>
      _guard(() => rust.gitUnstage(path: path, filePath: filePath));

  @override
  Future<void> unstageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) => _guard(
    () => rust.gitUnstageArea(
      path: path,
      area: _toRustArea(area),
      filePath: filePath,
    ),
  );

  @override
  Future<void> discard({required String path, String? filePath}) =>
      _guard(() => rust.gitDiscard(path: path, filePath: filePath));

  @override
  Future<void> discardArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) => _guard(
    () => rust.gitDiscardArea(
      path: path,
      area: _toRustArea(area),
      filePath: filePath,
    ),
  );

  @override
  Future<String> commit({required String path, required String message}) =>
      _guard(() => rust.gitCommit(path: path, message: message));

  @override
  Future<String> amendCommit({required String path, required String message}) =>
      _guard(() => rust.gitCommitAmend(path: path, message: message));

  @override
  Future<void> fetch(String path) => _guard(() => rust.gitFetch(path: path));

  @override
  Future<void> pull(String path) => _guard(() => rust.gitPull(path: path));

  @override
  Future<void> push(String path) => _guard(() => rust.gitPush(path: path));

  @override
  Future<List<GitStashEntry>> listStashes(String path) => _guard(() async {
    final entries = await rust.gitListStashes(path: path);
    return entries
        .map(
          (entry) => GitStashEntry(
            index: entry.index,
            reference: entry.reference,
            message: entry.message,
            oid: entry.oid,
          ),
        )
        .toList(growable: false);
  });

  @override
  Future<void> stash(String path) => _guard(() => rust.gitStash(path: path));

  @override
  Future<void> stashPop({
    required String path,
    required int stashIndex,
    required String stashOid,
  }) => _guard(
    () => rust.gitStashPop(
      path: path,
      stashIndex: stashIndex,
      stashOid: stashOid,
    ),
  );
}
