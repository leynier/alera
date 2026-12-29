import 'package:alera/src/shared/infra/git/git_workspace_comparison.dart';

import 'dart:async';
import 'dart:typed_data';

import 'package:alera/src/shared/infra/git/git_backend.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:alera/src/shared/infra/git/git_remote.dart';
import 'package:alera/src/shared/infra/git/git_worktree_entry.dart';

part 'fake_git_backend_defaults.dart';
part 'fake_git_backend_workspace_details.dart';
part 'fake_git_backend_diffs.dart';
part 'fake_git_backend_hosted_review.dart';
part 'fake_git_backend_status.dart';
part 'fake_git_backend_workspaces.dart';

/// In-memory [GitBackend] for unit tests. Field names mirror the behaviours the
/// previous `ProcessRunner` fakes configured, so tests can program repository
/// state and failure injection without spawning git.
class FakeGitBackend
    with
        _FakeGitBackendStatus,
        _FakeGitBackendDiffs,
        _FakeGitBackendHostedReview,
        _FakeGitBackendWorkspaceState,
        _FakeGitBackendWorkspaceDetails
    implements GitBackend {
  @override
  final List<GitBackendCall> calls = <GitBackendCall>[];

  bool isRepository = true;

  GitException? isRepositoryError;

  Future<void> Function(String path)? beforeIsGitRepository;

  /// Branches reported by [listBranches] and treated as existing by
  /// [branchExists]. The real backend sorts and de-duplicates; the fake does
  /// too so callers observe the same shape.
  @override
  List<String> sourceBranches = <String>['main'];

  bool listBranchesFails = false;

  @override
  String headBranch = 'main';

  @override
  bool headBranchFails = false;

  /// Names rejected by [isValidBranchName].
  final Set<String> invalidBranchNames = <String>{};

  /// Remotes reported by [listRemotes], keyed by name → url.
  @override
  Map<String, String?> remotesByName = <String, String?>{};

  /// When set, [listRemotes] throws.
  @override
  bool listRemotesFails = false;

  /// When set, [clone] throws [cloneError].
  bool cloneFails = false;
  GitException cloneError = const CloneFailedException(
    'fatal: could not clone',
  );

  /// Side effect invoked by a successful [clone] (e.g. to materialise the
  /// destination on disk).
  void Function(String url, String destinationPath)? onClone;

  GitStatusResult gitSubmoduleStatusResult = const GitStatusResult(entries: []);
  GitHistoryResult gitHistoryResult = const GitHistoryResult(
    items: <GitHistoryItem>[],
    hasIncomingChanges: false,
    hasOutgoingChanges: false,
    hasMore: false,
    limit: 50,
  );
  final List<Future<GitHistoryResult>> gitHistoryResultQueue =
      <Future<GitHistoryResult>>[];
  GitCommitCompareResult gitCommitCompareResult =
      _defaultGitCommitCompareResult();
  GitDiffResult gitCommitDiffResult = const GitDiffResult(files: []);
  GitRangeContext gitRangeContextResult = _defaultGitRangeContext();
  GitException? rangeContextError;
  @override
  GitRepositoryState gitRepositoryStateResult = const GitRepositoryState(
    branch: 'main',
  );
  List<GitStashEntry> gitStashEntries = const <GitStashEntry>[];
  String gitCommitOid = 'abc123';

  @override
  GitException? statusError;
  GitException? submoduleStatusError;
  GitException? historyError;
  GitException? commitCompareError;
  Completer<void>? commitCompareGate;
  GitException? commitDiffError;
  GitException? stageError;
  GitException? stageAreaError;
  GitException? unstageError;
  GitException? unstageAreaError;
  GitException? discardError;
  GitException? discardAreaError;
  GitException? commitError;
  GitException? amendCommitError;
  GitException? fetchError;
  void Function()? onFetch;
  GitException? pullError;
  GitException? pushError;
  GitException? stashError;
  GitException? stashPopError;

  @override
  Future<bool> isGitRepository(String path) async {
    calls.add(
      GitBackendCall('isGitRepository', <String, Object?>{'path': path}),
    );
    final before = beforeIsGitRepository;
    if (before != null) {
      await before(path);
    }
    final error = isRepositoryError;
    if (error != null) {
      throw error;
    }
    return isRepository;
  }

  @override
  Future<List<String>> listBranches(String path) async {
    calls.add(GitBackendCall('listBranches', <String, Object?>{'path': path}));
    if (listBranchesFails) {
      throw const GitInternalException('listBranches failed');
    }
    final unique = sourceBranches.toSet().toList()..sort();
    return unique;
  }

  @override
  Future<bool> branchExists(String repoPath, String branch) async {
    calls.add(
      GitBackendCall('branchExists', <String, Object?>{
        'repoPath': repoPath,
        'branch': branch,
      }),
    );
    return sourceBranches.contains(branch);
  }

  @override
  Future<bool> isValidBranchName(String name) async {
    calls.add(
      GitBackendCall('isValidBranchName', <String, Object?>{'name': name}),
    );
    return !invalidBranchNames.contains(name);
  }

  @override
  Future<void> clone({
    required String url,
    required String destinationPath,
  }) async {
    calls.add(
      GitBackendCall('clone', <String, Object?>{
        'url': url,
        'destinationPath': destinationPath,
      }),
    );
    if (cloneFails) {
      throw cloneError;
    }
    onClone?.call(url, destinationPath);
  }

  @override
  Future<GitStatusResult> statusForPath({
    required String path,
    required String filePath,
  }) async {
    calls.add(
      GitBackendCall('statusForPath', <String, Object?>{
        'path': path,
        'filePath': filePath,
      }),
    );
    return GitStatusResult(
      entries: gitStatusResult.entriesForPath(filePath),
      groups: GitChangeGroup.fromEntries(
        gitStatusResult.entriesForPath(filePath),
      ),
    );
  }

  @override
  Future<GitStatusResult> submoduleStatus({
    required String path,
    required String submodulePath,
    required GitChangeArea area,
  }) async {
    calls.add(
      GitBackendCall('submoduleStatus', <String, Object?>{
        'path': path,
        'submodulePath': submodulePath,
        'area': area,
      }),
    );
    final error = submoduleStatusError;
    if (error != null) {
      throw error;
    }
    return gitSubmoduleStatusResult;
  }

  @override
  Future<GitHistoryResult> history(
    String path, {
    int? limit,
    String? baseRef,
  }) async {
    calls.add(
      GitBackendCall('history', <String, Object?>{
        'path': path,
        'limit': limit,
        'baseRef': baseRef,
      }),
    );
    final error = historyError;
    if (error != null) {
      throw error;
    }
    if (gitHistoryResultQueue.isNotEmpty) {
      return gitHistoryResultQueue.removeAt(0);
    }
    return gitHistoryResult;
  }

  @override
  Future<GitCommitCompareResult> commitCompare({
    required String path,
    required String commitId,
  }) async {
    calls.add(
      GitBackendCall('commitCompare', <String, Object?>{
        'path': path,
        'commitId': commitId,
      }),
    );
    final error = commitCompareError;
    if (error != null) {
      throw error;
    }
    final gate = commitCompareGate;
    if (gate != null && !gate.isCompleted) {
      commitCompareGate = null;
      await gate.future;
    }
    return gitCommitCompareResult;
  }

  @override
  Future<GitDiffResult> commitDiff({
    required String path,
    required String commitOid,
    String? parentOid,
    String? filePath,
    String? oldPath,
  }) async {
    calls.add(
      GitBackendCall('commitDiff', <String, Object?>{
        'path': path,
        'commitOid': commitOid,
        'parentOid': parentOid,
        'filePath': filePath,
        'oldPath': oldPath,
      }),
    );
    final error = commitDiffError;
    if (error != null) {
      throw error;
    }
    return gitCommitDiffResult;
  }

  @override
  Future<GitRangeContext> rangeContext(
    String path, {
    required String baseRef,
    int commitLimit = 40,
    String? headRef,
  }) async {
    calls.add(
      GitBackendCall('rangeContext', <String, Object?>{
        'path': path,
        'baseRef': baseRef,
        'commitLimit': commitLimit,
        'headRef': headRef,
      }),
    );
    final error = rangeContextError;
    if (error != null) {
      throw error;
    }
    return gitRangeContextResult;
  }

  @override
  Future<GitRepositoryState> repositoryState(String path) async {
    calls.add(
      GitBackendCall('repositoryState', <String, Object?>{'path': path}),
    );
    return gitRepositoryStateResult;
  }

  @override
  Future<void> stage({required String path, String? filePath}) async {
    calls.add(
      GitBackendCall('stage', <String, Object?>{
        'path': path,
        'filePath': filePath,
      }),
    );
    final error = stageError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> stageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) async {
    calls.add(
      GitBackendCall('stageArea', <String, Object?>{
        'path': path,
        'area': area,
        'filePath': filePath,
      }),
    );
    final error = stageAreaError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> unstage({required String path, String? filePath}) async {
    calls.add(
      GitBackendCall('unstage', <String, Object?>{
        'path': path,
        'filePath': filePath,
      }),
    );
    final error = unstageError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> unstageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) async {
    calls.add(
      GitBackendCall('unstageArea', <String, Object?>{
        'path': path,
        'area': area,
        'filePath': filePath,
      }),
    );
    final error = unstageAreaError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> discard({required String path, String? filePath}) async {
    calls.add(
      GitBackendCall('discard', <String, Object?>{
        'path': path,
        'filePath': filePath,
      }),
    );
    final error = discardError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> discardArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) async {
    calls.add(
      GitBackendCall('discardArea', <String, Object?>{
        'path': path,
        'area': area,
        'filePath': filePath,
      }),
    );
    final error = discardAreaError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<String> commit({required String path, required String message}) async {
    calls.add(
      GitBackendCall('commit', <String, Object?>{
        'path': path,
        'message': message,
      }),
    );
    final error = commitError;
    if (error != null) {
      throw error;
    }
    return gitCommitOid;
  }

  @override
  Future<String> amendCommit({
    required String path,
    required String message,
  }) async {
    calls.add(
      GitBackendCall('amendCommit', <String, Object?>{
        'path': path,
        'message': message,
      }),
    );
    final error = amendCommitError;
    if (error != null) {
      throw error;
    }
    return gitCommitOid;
  }

  @override
  Future<void> fetch(String path) async {
    calls.add(GitBackendCall('fetch', <String, Object?>{'path': path}));
    onFetch?.call();
    final error = fetchError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> pull(String path) async {
    calls.add(GitBackendCall('pull', <String, Object?>{'path': path}));
    final error = pullError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> push(String path) async {
    calls.add(GitBackendCall('push', <String, Object?>{'path': path}));
    final error = pushError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<List<GitStashEntry>> listStashes(String path) async {
    calls.add(GitBackendCall('listStashes', <String, Object?>{'path': path}));
    return gitStashEntries;
  }

  @override
  Future<void> stash(String path) async {
    calls.add(GitBackendCall('stash', <String, Object?>{'path': path}));
    final error = stashError;
    if (error != null) {
      throw error;
    }
  }

  @override
  Future<void> stashPop({
    required String path,
    required int stashIndex,
    required String stashOid,
  }) async {
    calls.add(
      GitBackendCall('stashPop', <String, Object?>{
        'path': path,
        'stashIndex': stashIndex,
        'stashOid': stashOid,
      }),
    );
    final error = stashPopError;
    if (error != null) {
      throw error;
    }
  }
}
