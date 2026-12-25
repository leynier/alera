part of 'workspace_git_diff_panel.dart';

/// Section and folder actions while the file filter is active. Git resolves an
/// area or a folder again from the full status, so these send only the files
/// the filter shows.
extension on _WorkspaceGitDiffPanelState {
  Future<void> _stageVisible(GitChangeArea? area, String? folderPath) async {
    final entries = _visibleEntries(area, folderPath);
    await _run(() => _notifier.stageEntries(entries), successMessage: 'Staged');
  }

  Future<void> _unstageVisible(GitChangeArea? area, String? folderPath) async {
    final entries = _visibleEntries(area, folderPath);
    await _run(
      () => _notifier.unstageEntries(entries),
      successMessage: 'Unstaged',
    );
  }

  Future<void> _discardVisible(GitChangeArea? area, String? folderPath) async {
    final entries = _visibleEntries(
      area,
      folderPath,
    ).where((entry) => entry.canDiscardFromParent).toList(growable: false);
    if (entries.isEmpty) {
      return;
    }
    final fileCount = entries.map((entry) => entry.path).toSet().length;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: 'Discard Changes?',
        message: fileCount == 1
            ? 'This permanently discards changes in "${entries.first.path}". Files hidden by the filter are kept.'
            : 'This permanently discards changes in the $fileCount files shown by the filter. Files hidden by the filter are kept.',
        confirmLabel: 'Discard',
        destructive: true,
      ),
    );
    if (confirmed != true || !mounted) {
      return;
    }
    await _run(
      () => _notifier.discardEntries(entries),
      successMessage: 'Changes discarded',
    );
  }

  List<GitChangeEntry> _visibleEntries(
    GitChangeArea? area,
    String? folderPath,
  ) {
    final status = ref
        .read(
          workspaceSourceControlControllerProvider(
            widget.sourceControlScope.path,
          ),
        )
        .value
        ?.status;
    if (status == null) {
      return const <GitChangeEntry>[];
    }
    return _filteredStatus(status).entries
        .where(
          (entry) =>
              (area == null || entry.area == area) &&
              (folderPath == null || entry.path.startsWith('$folderPath/')),
        )
        .toList(growable: false);
  }
}
