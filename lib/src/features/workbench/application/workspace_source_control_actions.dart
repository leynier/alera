part of 'workspace_source_control_controller.dart';

mixin _WorkspaceSourceControlActions on _$WorkspaceSourceControlController {
  Future<void> runReviewedAction(
    Future<void> Function(GitBackend backend) operation,
  ) async {
    if (state.asData?.value.isBusy ?? false) {
      throw const GitConflictException(
        'Another Git action is already running.',
      );
    }
    await _run(.commitPush, operation);
  }

  Future<void> refresh() => _run(.refresh, (_) async {});

  Future<void> stage(String? filePath) => _run(
    .stage,
    (backend) => backend.stage(path: workspacePath, filePath: filePath),
  );

  Future<void> stageArea(GitChangeArea area, {String? filePath}) => _run(
    .stage,
    (backend) =>
        backend.stageArea(path: workspacePath, area: area, filePath: filePath),
  );

  Future<void> stageEntry(GitChangeEntry entry) {
    if (!entry.canStageFromParent) {
      return Future<void>.value();
    }
    return _run(.stage, (backend) async {
      if (_inexactRenamePath(entry) case final filePath?) {
        return backend.stageArea(
          path: workspacePath,
          area: entry.area,
          filePath: filePath,
        );
      }
      for (final filePath in _actionPaths(entry)) {
        await backend.stage(path: workspacePath, filePath: filePath);
      }
    });
  }

  Future<void> unstage(String? filePath) => _run(
    .unstage,
    (backend) => backend.unstage(path: workspacePath, filePath: filePath),
  );

  Future<void> unstageArea(GitChangeArea area, {String? filePath}) => _run(
    .unstage,
    (backend) => backend.unstageArea(
      path: workspacePath,
      area: area,
      filePath: filePath,
    ),
  );

  Future<void> unstageEntry(GitChangeEntry entry) {
    if (!entry.canUnstageFromParent) {
      return Future<void>.value();
    }
    return _run(.unstage, (backend) async {
      if (_inexactRenamePath(entry) case final filePath?) {
        return backend.unstageArea(
          path: workspacePath,
          area: entry.area,
          filePath: filePath,
        );
      }
      for (final filePath in _actionPaths(entry)) {
        await backend.unstage(path: workspacePath, filePath: filePath);
      }
    });
  }

  Future<void> discard(String? filePath) => _run(
    .discard,
    (backend) => backend.discard(path: workspacePath, filePath: filePath),
  );

  Future<void> discardArea(GitChangeArea area, {String? filePath}) => _run(
    .discard,
    (backend) => backend.discardArea(
      path: workspacePath,
      area: area,
      filePath: filePath,
    ),
  );

  Future<void> discardEntry(GitChangeEntry entry) {
    if (!entry.canDiscardFromParent) {
      return Future<void>.value();
    }
    return _run(.discard, (backend) async {
      if (_inexactRenamePath(entry) case final filePath?) {
        return backend.discardArea(
          path: workspacePath,
          area: entry.area,
          filePath: filePath,
        );
      }
      for (final filePath in _actionPaths(entry)) {
        await backend.discard(path: workspacePath, filePath: filePath);
      }
    });
  }

  Future<void> stageEntries(List<GitChangeEntry> entries) => _run(
    .stage,
    (backend) => _forEachActionPath(
      entries.where((entry) => entry.canStageFromParent),
      (area, filePath) => backend.stageArea(
        path: workspacePath,
        area: area,
        filePath: filePath,
      ),
    ),
  );

  Future<void> unstageEntries(List<GitChangeEntry> entries) => _run(
    .unstage,
    (backend) => _forEachActionPath(
      entries.where((entry) => entry.canUnstageFromParent),
      (area, filePath) => backend.unstageArea(
        path: workspacePath,
        area: area,
        filePath: filePath,
      ),
    ),
  );

  Future<void> discardEntries(List<GitChangeEntry> entries) => _run(
    .discard,
    (backend) => _forEachActionPath(
      entries.where((entry) => entry.canDiscardFromParent),
      (area, filePath) => backend.discardArea(
        path: workspacePath,
        area: area,
        filePath: filePath,
      ),
    ),
  );

  Future<void> _forEachActionPath(
    Iterable<GitChangeEntry> entries,
    Future<void> Function(GitChangeArea area, String filePath) operation,
  ) async {
    final refusals = <String>{};
    for (final entry in entries) {
      final inexactRename = _inexactRenamePath(entry);
      final paths = inexactRename == null
          ? _actionPaths(entry)
          : <String>[inexactRename];
      try {
        for (final filePath in paths) {
          await operation(entry.area, filePath);
        }
      } on GitConflictException catch (error) {
        // One refused file must not keep the others from being handled.
        refusals.add(error.context);
      }
    }
    if (refusals.isNotEmpty) throw GitConflictException(refusals.join('\n'));
  }

  /// The runtime shows a name that is not valid UTF-8 with U+FFFD in it. A text
  /// that names nothing is sent as it is, for the runtime to refuse.
  bool _mayBeInexact(String path) => path.isEmpty || path.contains('\u{FFFD}');

  /// The one path to send for a rename with such a name. A single request covers
  /// both names, so a refusal comes before either of them has changed.
  String? _inexactRenamePath(GitChangeEntry entry) {
    final paths = _actionPaths(entry);
    if (paths.length < 2) return null;
    return paths.reversed.where(_mayBeInexact).firstOrNull;
  }

  Future<void> commit(String message) => _run(
    .commit,
    (backend) => backend.commit(path: workspacePath, message: message.trim()),
  );

  Future<void> commitAndPush(String message) =>
      _run(.commitPush, (backend) async {
        await backend.commit(path: workspacePath, message: message.trim());
        await backend.push(workspacePath);
      });

  Future<void> commitAndSync(String message) =>
      _run(.commitSync, (backend) async {
        await backend.commit(path: workspacePath, message: message.trim());
        if (!(state.asData?.value.repositoryState.hasUpstream ?? false)) {
          throw const NoUpstreamException('set an upstream before syncing');
        }
        await backend.pull(workspacePath);
        await backend.push(workspacePath);
      });

  Future<void> amendCommit(String message) => _run(
    .amend,
    (backend) =>
        backend.amendCommit(path: workspacePath, message: message.trim()),
  );

  Future<void> fetch() =>
      _run(.fetch, (backend) => backend.fetch(workspacePath));

  Future<void> pull() => _run(.pull, (backend) => backend.pull(workspacePath));

  Future<void> push() => _run(.push, (backend) => backend.push(workspacePath));

  Future<void> sync() => _run(.sync, (backend) async {
    if (!(state.asData?.value.repositoryState.hasUpstream ?? false)) {
      throw const NoUpstreamException('set an upstream before syncing');
    }
    await backend.pull(workspacePath);
    await backend.push(workspacePath);
  });

  Future<void> stash() =>
      _run(.stash, (backend) => backend.stash(workspacePath));

  Future<void> stashPop(GitStashEntry stash) => _run(
    .stashPop,
    (backend) => backend.stashPop(
      path: workspacePath,
      stashIndex: stash.index,
      stashOid: stash.oid,
    ),
  );

  Future<String> checkoutBranch(String branch) async {
    await _run(
      .checkout,
      (backend) => backend.checkoutBranch(path: workspacePath, branch: branch),
    );
    return state.requireValue.repositoryState.branch;
  }

  Future<void> createAndCheckoutBranch(String branch) => _run(
    .createBranch,
    (backend) =>
        backend.createAndCheckoutBranch(path: workspacePath, branch: branch),
  );

  Future<void> _run(
    WorkspaceSourceControlAction action,
    Future<void> Function(GitBackend backend) operation,
  );
  List<String> _actionPaths(GitChangeEntry entry);
}
