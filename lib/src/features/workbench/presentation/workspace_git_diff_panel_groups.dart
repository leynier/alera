part of 'workspace_git_diff_panel.dart';

class const _GitDiffGroups({
  required final String workspaceId,
  required final List<GitChangeGroup> groups,
  required final String workspacePath,
  required final GitDiffViewMode viewMode,
  required final bool busy,
  required final Set<String> collapsedSections,
  required final Set<String> collapsedTreeNodes,
  required final Set<String> expandedSubmodules,
  required final ValueChanged<String> onToggleSection,
  required final ValueChanged<String> onToggleTreeNode,
  required final ValueChanged<GitChangeEntry> onToggleSubmodule,
  required final OpenGitDiffTabCallback onOpenGitDiff,
  final ValueChanged<String>? onOpenFile,
  required final ValueChanged<GitChangeEntry> onComment,
  required final ValueChanged<String> onRevealInExplorer,
  required final ValueChanged<GitChangeEntry> onStage,
  required final ValueChanged<GitChangeEntry> onUnstage,
  required final ValueChanged<GitChangeEntry> onDiscard,
  required final void Function(GitChangeArea area, String? filePath)
  onStageArea,
  required final void Function(GitChangeArea area, String? filePath)
  onUnstageArea,
  required final void Function(GitChangeArea area, String? filePath)
  onDiscardArea,
  required final ValueChanged<String?> onStagePath,
  required final ValueChanged<String?> onUnstagePath,
  required final ValueChanged<String?> onDiscardPath,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _ChangeRowFocusTraversal(
      child: CustomScrollView(
        slivers: <Widget>[
          const SliverToBoxAdapter(child: SizedBox(height: AleraTokens.space6)),
          for (final group in groups)
            if (group.entries.isNotEmpty) ...<Widget>[
              SliverToBoxAdapter(
                key: ValueKey<String>(_sectionKeyForGroup(group)),
                child: _buildHeader(group),
              ),
              if (!collapsedSections.contains(_sectionKeyForGroup(group)))
                ..._buildRowSlivers(group),
              const SliverToBoxAdapter(
                child: SizedBox(height: AleraTokens.space8),
              ),
            ],
          const SliverToBoxAdapter(child: SizedBox(height: AleraTokens.space6)),
        ],
      ),
    );
  }

  Widget _buildHeader(GitChangeGroup group) {
    return _GitDiffGroupHeader(
      group: group,
      collapsed: collapsedSections.contains(_sectionKeyForGroup(group)),
      busy: busy,
      onToggleCollapsed: () => onToggleSection(_sectionKeyForGroup(group)),
      onStage: () => _stagePath(group, null),
      onUnstage: () => _unstagePath(group, null),
      onDiscard: () => _discardPath(group, null),
      canStage: group.entries.any((entry) => entry.canStageFromParent),
      canUnstage: group.entries.any((entry) => entry.canUnstageFromParent),
      canDiscard: group.entries.any((entry) => entry.canDiscardFromParent),
    );
  }

  List<Widget> _buildRowSlivers(GitChangeGroup group) {
    final slivers = <Widget>[];
    for (final run in _changeRowRuns(
      viewMode == GitDiffViewMode.flat
          ? _flatChangeRows(group)
          : _treeChangeRows(group, collapsedTreeNodes),
      expandedSubmodules: expandedSubmodules,
    )) {
      slivers.add(
        _GitChangeRowSliver(
          // The position keeps the rows of a run mounted when a refresh changes
          // which file comes first.
          key: ValueKey<String>(
            '${_sectionKeyForGroup(group)}:rows:${slivers.length}',
          ),
          run: run,
          itemBuilder: (row) => _buildRow(group, row),
        ),
      );
      if (run.expandedSubmodule case final row?) {
        slivers.add(
          _SubmoduleChanges(
            key: ValueKey<String>(
              '${_sectionKeyForGroup(group)}:submodule:${row.entry.id}',
            ),
            workspaceId: workspaceId,
            workspacePath: workspacePath,
            entry: row.entry,
            depth: row.depth + 1,
            busy: busy,
            onOpenGitDiff: onOpenGitDiff,
            onOpenFile: onOpenFile,
            onComment: onComment,
            onRevealInExplorer: onRevealInExplorer,
          ),
        );
      }
    }
    return slivers;
  }

  Widget _buildRow(GitChangeGroup group, _GitChangeRow row) {
    return switch (row) {
      _GitFileChangeRow() => _buildFileRow(group, row),
      _GitDirectoryChangeRow() => _buildDirectoryRow(group, row),
    };
  }

  Widget _buildFileRow(GitChangeGroup group, _GitFileChangeRow row) {
    final entry = row.entry;
    return _GitDiffFileRow(
      workspaceId: workspaceId,
      entry: entry,
      absolutePath: _terminalPathForGitEntry(workspacePath, entry.path),
      depth: row.depth,
      showRelativePath: viewMode == GitDiffViewMode.flat,
      showAreaMarker: group.unified,
      busy: busy,
      onOpenFile: onOpenFile == null ? null : () => onOpenFile!(entry.path),
      onComment: () => onComment(entry),
      onRevealInExplorer: () => onRevealInExplorer(entry.path),
      onStage: onStage,
      onUnstage: onUnstage,
      onDiscard: onDiscard,
      submoduleExpanded: expandedSubmodules.contains(entry.id),
      onToggleSubmodule: () => onToggleSubmodule(entry),
      onTap: entry.isSubmoduleWorktreeOnly
          ? () => onToggleSubmodule(entry)
          : () => unawaited(
              onOpenGitDiff(
                relativePath: entry.path,
                area: entry.area,
                scope: .file,
                preview: true,
              ),
            ),
    );
  }

  Widget _buildDirectoryRow(GitChangeGroup group, _GitDirectoryChangeRow row) {
    final path = row.row.path;
    final nodeKey = _treeNodeKey(group, path);
    return _GitDiffDirectoryRow(
      workspaceId: workspaceId,
      row: row.row,
      absolutePath: _terminalPathForGitEntry(workspacePath, path),
      busy: busy,
      collapsed: collapsedTreeNodes.contains(nodeKey),
      canStage: row.capabilities.canStage,
      canUnstage: row.capabilities.canUnstage,
      canDiscard: row.capabilities.canDiscard,
      onTap: () => onToggleTreeNode(nodeKey),
      onOpenFile: null,
      onRevealInExplorer: () => onRevealInExplorer(path),
      onStage: () => _stagePath(group, path),
      onUnstage: () => _unstagePath(group, path),
      onDiscard: () => _discardPath(group, path),
    );
  }

  void _stagePath(GitChangeGroup group, String? path) =>
      group.unified ? onStagePath(path) : onStageArea(group.area, path);

  void _unstagePath(GitChangeGroup group, String? path) =>
      group.unified ? onUnstagePath(path) : onUnstageArea(group.area, path);

  void _discardPath(GitChangeGroup group, String? path) =>
      group.unified ? onDiscardPath(path) : onDiscardArea(group.area, path);
}

String _sectionKeyForGroup(GitChangeGroup group) {
  return group.unified ? 'section:unified' : 'section:${group.area.key}';
}

String _treeNodeKey(GitChangeGroup group, String path) {
  return 'folder:${group.unified ? 'unified' : group.area.key}:$path';
}

class const _GitDiffGroupHeader({
  required final GitChangeGroup group,
  required final bool collapsed,
  required final bool busy,
  required final VoidCallback onToggleCollapsed,
  required final VoidCallback onStage,
  required final VoidCallback onUnstage,
  required final VoidCallback onDiscard,
  required final bool canStage,
  required final bool canUnstage,
  required final bool canDiscard,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      depth: 0,
      onTap: onToggleCollapsed,
      child: Row(
        children: <Widget>[
          Icon(
            collapsed ? AleraIcons.chevronRight : AleraIcons.chevronDown,
            size: 14,
            color: AleraTokens.foregroundMuted,
          ),
          const SizedBox(width: AleraTokens.space4),
          Expanded(
            child: Text(
              group.label,
              maxLines: 1,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.labelSmall
                  ?.copyWith(color: AleraTokens.foregroundMuted),
            ),
          ),
          WorkbenchScrollableActions(
            children: <Widget>[
              Text(
                '${group.entries.length}',
                style: Theme.of(context).textTheme.labelSmall
                    ?.copyWith(color: AleraTokens.foregroundFaint),
              ),
              const SizedBox(width: AleraTokens.space6),
              _AreaActions(
                busy: busy,
                onStage: onStage,
                onUnstage: onUnstage,
                onDiscard: onDiscard,
                canStage: canStage,
                canUnstage: canUnstage,
                canDiscard: canDiscard,
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class const _GitDiffMessage({required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space16),
        child: Text(
          message,
          textAlign: .center,
          style: Theme.of(context).textTheme.bodySmall
              ?.copyWith(color: AleraTokens.foregroundMuted),
        ),
      ),
    );
  }
}
