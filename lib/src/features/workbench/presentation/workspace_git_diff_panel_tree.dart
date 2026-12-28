part of 'workspace_git_diff_panel.dart';

class const _GitDiffDirectoryRow({
  required final String workspaceId,
  required final GitChangeTreeRow row,
  required final String absolutePath,
  required final bool busy,
  required final bool collapsed,
  required final bool canStage,
  required final bool canUnstage,
  required final bool canDiscard,
  required final VoidCallback onTap,
  final VoidCallback? onOpenFile,
  required final VoidCallback onRevealInExplorer,
  required final VoidCallback onStage,
  required final VoidCallback onUnstage,
  required final VoidCallback onDiscard,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      depth: row.depth,
      onTap: onTap,
      onSecondaryTapDown: (details) =>
          unawaited(_openMenu(context, details.globalPosition)),
      onLongPressStart: (details) =>
          unawaited(_openMenu(context, details.globalPosition)),
      child: Row(
        children: <Widget>[
          Icon(
            collapsed ? AleraIcons.chevronRight : AleraIcons.chevronDown,
            size: 14,
            color: AleraTokens.foregroundMuted,
          ),
          const SizedBox(width: AleraTokens.space2),
          Expanded(
            child: _GitPathDragRegion(
              workspaceId: workspaceId,
              absolutePath: absolutePath,
              label: row.name,
              isDirectory: true,
              child: Row(
                children: <Widget>[
                  AleraFileIcon(
                    pathOrName: row.name,
                    kind: .folder,
                    isExpanded: !collapsed,
                    size: 15,
                  ),
                  const SizedBox(width: AleraTokens.space6),
                  Expanded(
                    child: Text(
                      row.name,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                  ),
                ],
              ),
            ),
          ),
          WorkbenchScrollableActions(
            children: <Widget>[
              Text(
                '${row.fileCount}',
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

  Future<void> _openMenu(BuildContext context, Offset position) {
    return askAboutEnclosingSubject(
      context,
      () => _showGitChangeContextMenu(
        context,
        position,
        canOpenFile: onOpenFile != null,
        canComment: false,
        canStage: canStage,
        canUnstage: canUnstage,
        canDiscard: canDiscard,
        busy: busy,
        onOpenFile: onOpenFile,
        onComment: null,
        onRevealInExplorer: onRevealInExplorer,
        onStage: onStage,
        onUnstage: onUnstage,
        onDiscard: onDiscard,
      ),
    );
  }
}

class const _GitDiffFileRow({
  required final String workspaceId,
  required final GitChangeEntry entry,
  required final String absolutePath,
  required final int depth,
  required final VoidCallback onTap,
  required final bool busy,
  final VoidCallback? onOpenFile,
  required final VoidCallback onComment,
  required final VoidCallback onRevealInExplorer,
  required final ValueChanged<GitChangeEntry> onStage,
  required final ValueChanged<GitChangeEntry> onUnstage,
  required final ValueChanged<GitChangeEntry> onDiscard,
  final bool showRelativePath = false,
  final bool showAreaMarker = false,
  final bool submoduleExpanded = false,
  final VoidCallback? onToggleSubmodule,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      depth: depth,
      onTap: onTap,
      onSecondaryTapDown: (details) =>
          unawaited(_openMenu(context, details.globalPosition)),
      onLongPressStart: (details) =>
          unawaited(_openMenu(context, details.globalPosition)),
      child: Row(
        children: <Widget>[
          if (entry.isExpandableSubmodule)
            GestureDetector(
              behavior: .opaque,
              onTap: onToggleSubmodule,
              child: Padding(
                padding: const EdgeInsets.only(right: AleraTokens.space2),
                child: Icon(
                  submoduleExpanded
                      ? AleraIcons.chevronDown
                      : AleraIcons.chevronRight,
                  size: 14,
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            )
          else
            const SizedBox(width: 16),
          Expanded(
            child: _GitPathDragRegion(
              workspaceId: workspaceId,
              absolutePath: absolutePath,
              label: showRelativePath ? entry.path : entry.path.split('/').last,
              isDirectory: entry.submodule != null,
              child: Row(
                children: <Widget>[
                  AleraFileIcon(pathOrName: entry.path, kind: .file, size: 15),
                  const SizedBox(width: AleraTokens.space6),
                  Expanded(
                    child: Text(
                      showRelativePath
                          ? entry.path
                          : entry.path.split('/').last,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (entry.isSubmoduleWorktreeOnly)
            Tooltip(
              message: 'Manage inside submodule',
              child: Text(
                'Inside',
                style: Theme.of(context).textTheme.labelSmall
                    ?.copyWith(color: AleraTokens.foregroundFaint),
              ),
            ),
          if (entry.isSubmoduleWorktreeOnly)
            const SizedBox(width: AleraTokens.space4),
          WorkbenchScrollableActions(
            children: <Widget>[
              _GitStatusLabel(
                status: entry.status,
                area: entry.area,
                showAreaMarker: showAreaMarker,
              ),
              const SizedBox(width: AleraTokens.space6),
              _LineStats(added: entry.added, removed: entry.removed),
              const SizedBox(width: AleraTokens.space4),
              _GitFileActions(
                entry: entry,
                busy: busy,
                onStage: onStage,
                onUnstage: onUnstage,
                onDiscard: onDiscard,
              ),
            ],
          ),
        ],
      ),
    );
  }

  Future<void> _openMenu(BuildContext context, Offset position) {
    return askAboutEnclosingSubject(
      context,
      () => _showGitChangeContextMenu(
        context,
        position,
        canOpenFile:
            onOpenFile != null && entry.status != GitChangeStatus.deleted,
        canComment: true,
        canStage: entry.canStageFromParent,
        canUnstage: entry.canUnstageFromParent,
        canDiscard: entry.canDiscardFromParent,
        busy: busy,
        onOpenFile: onOpenFile,
        onComment: onComment,
        onRevealInExplorer: onRevealInExplorer,
        onStage: () => onStage(entry),
        onUnstage: () => onUnstage(entry),
        onDiscard: () => onDiscard(entry),
      ),
    );
  }
}
