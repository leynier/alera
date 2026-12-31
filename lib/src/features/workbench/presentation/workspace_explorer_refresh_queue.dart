part of 'workspace_explorer.dart';

extension _WorkspaceExplorerRefreshQueue on _WorkspaceExplorerState {
  Future<void> _replaceDirectoryChildren(
    String relativePath,
    List<native.WorkspaceFileEntry> children, {
    int? generation,
  }) {
    final operationGeneration = generation ?? _explorerGeneration;
    if (!_isCurrentExplorerGeneration(operationGeneration)) {
      return Future<void>.value();
    }
    final waiter = Completer<void>();
    final pending = _pendingDirectoryReplacements[relativePath];
    if (pending != null && pending.generation == operationGeneration) {
      pending.children = children;
      pending.waiters.add(waiter);
    } else {
      pending?.complete();
      _pendingDirectoryReplacements[relativePath] =
          _PendingExplorerDirectoryReplacement(
            generation: operationGeneration,
            children: children,
            waiters: <Completer<void>>[waiter],
          );
    }
    if (!_directoryReplacementRunning) {
      _directoryReplacementRunning = true;
      unawaited(_drainDirectoryReplacementQueue());
    }
    return waiter.future;
  }

  Future<void> _drainDirectoryReplacementQueue() async {
    try {
      // Lets a caller that loads several folders queue all of them first.
      await Future<void>.value();
      while (_pendingDirectoryReplacements.isNotEmpty) {
        final relativePath = _pendingDirectoryReplacements.keys.first;
        final pending = _pendingDirectoryReplacements.remove(relativePath)!;
        final added = _takePendingNewDirectories(pending.generation);
        final projectionRequestId = ++_projectionRequestId;
        try {
          if (!_isCurrentExplorerGeneration(pending.generation)) {
            continue;
          }
          final projection = await _workspaceFiles.projectExplorerTree(
            workspaceName: widget.workspace.name,
            workspacePath: widget.workspace.path,
            directories: <native.WorkspaceExplorerDirectoryChildren>[
              ..._directorySnapshots(),
              for (final MapEntry(:key, :value) in added.entries)
                native.WorkspaceExplorerDirectoryChildren(
                  relativePath: key,
                  children: value.children,
                ),
            ],
            replacement: native.WorkspaceExplorerDirectoryChildren(
              relativePath: relativePath,
              children: pending.children,
            ),
          );
          if (_isCurrentExplorerGeneration(pending.generation) &&
              projectionRequestId == _projectionRequestId) {
            _applyProjection(projection);
            unawaited(_syncWatchedDirectories(generation: pending.generation));
          }
        } catch (error, stackTrace) {
          for (final replacement in [pending, ...added.values]) {
            replacement.completeError(error, stackTrace);
          }
        } finally {
          for (final replacement in [pending, ...added.values]) {
            replacement.complete();
          }
        }
      }
    } finally {
      _directoryReplacementRunning = false;
      if (_pendingDirectoryReplacements.isNotEmpty && mounted) {
        _directoryReplacementRunning = true;
        unawaited(_drainDirectoryReplacementQueue());
      }
    }
  }

  /// Takes the queued folders that are not loaded yet: they replace nothing,
  /// so one projection can add all of them.
  Map<String, _PendingExplorerDirectoryReplacement> _takePendingNewDirectories(
    int generation,
  ) {
    final added = <String, _PendingExplorerDirectoryReplacement>{
      for (final MapEntry(:key, :value)
          in _pendingDirectoryReplacements.entries)
        if (value.generation == generation &&
            !_childrenByDirectory.containsKey(key))
          key: value,
    };
    added.keys.forEach(_pendingDirectoryReplacements.remove);
    return added;
  }

  void _resetPendingDirectoryReplacements() {
    for (final pending in _pendingDirectoryReplacements.values) {
      pending.complete();
    }
    _pendingDirectoryReplacements.clear();
  }
}

class _PendingExplorerDirectoryReplacement {
  _PendingExplorerDirectoryReplacement({
    required this.generation,
    required this.children,
    required this.waiters,
  });

  final int generation;
  List<native.WorkspaceFileEntry> children;
  final List<Completer<void>> waiters;

  void complete() {
    for (final waiter in waiters) {
      if (!waiter.isCompleted) {
        waiter.complete();
      }
    }
  }

  void completeError(Object error, StackTrace stackTrace) {
    for (final waiter in waiters) {
      if (!waiter.isCompleted) {
        waiter.completeError(error, stackTrace);
      }
    }
  }
}

class _PendingExplorerWatcherUpdate {
  _PendingExplorerWatcherUpdate({
    required this.generation,
    required this.handle,
    required this.watchedRelativePaths,
    required this.waiters,
  });

  final int generation;
  final native.WorkspaceExplorerWatcherHandle handle;
  List<String> watchedRelativePaths;
  final List<Completer<void>> waiters;

  void complete() {
    for (final waiter in waiters) {
      if (!waiter.isCompleted) {
        waiter.complete();
      }
    }
  }
}
