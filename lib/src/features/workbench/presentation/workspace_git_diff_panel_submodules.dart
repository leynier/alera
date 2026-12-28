part of 'workspace_git_diff_panel.dart';

/// The sliver with the changes inside an expanded submodule.
class const _SubmoduleChanges({
  super.key,
  required final String workspaceId,
  required final String workspacePath,
  required final GitChangeEntry entry,
  required final int depth,
  required final bool busy,
  required final OpenGitDiffTabCallback onOpenGitDiff,
  final ValueChanged<String>? onOpenFile,
  required final ValueChanged<GitChangeEntry> onComment,
  required final ValueChanged<String> onRevealInExplorer,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final status = ref.watch(
      workspaceSubmoduleStatusProvider(
        workspacePath: workspacePath,
        submodulePath: entry.path,
        area: entry.area,
      ),
    );
    return status.when(
      loading: () => SliverToBoxAdapter(
        child: _SubmoduleFeedbackRow(
          depth: depth,
          message: 'Loading submodule changes…',
        ),
      ),
      error: (error, _) => SliverToBoxAdapter(
        child: _SubmoduleFeedbackRow(
          depth: depth,
          message: 'Could not load submodule changes',
          tooltip: userFacingErrorMessage(error),
        ),
      ),
      data: (result) {
        if (result.entries.isEmpty) {
          return SliverToBoxAdapter(
            child: _SubmoduleFeedbackRow(
              depth: depth,
              message: 'No changes in submodule',
            ),
          );
        }
        final keys = _UniqueKeys();
        return SliverList(
          delegate: _lazyRowDelegate(
            keys: <String>[
              for (final child in result.entries) keys.of(child.id),
            ],
            itemBuilder: (index) => _buildRow(result.entries[index]),
          ),
        );
      },
    );
  }

  Widget _buildRow(GitChangeEntry child) {
    return _GitDiffFileRow(
      workspaceId: workspaceId,
      entry: child,
      absolutePath: _terminalPathForGitEntry(workspacePath, child.path),
      depth: depth,
      showRelativePath: true,
      busy: busy,
      onOpenFile: onOpenFile == null ? null : () => onOpenFile!(child.path),
      onComment: () => onComment(child),
      onRevealInExplorer: () => onRevealInExplorer(child.path),
      onStage: (_) {},
      onUnstage: (_) {},
      onDiscard: (_) {},
      onTap: () => unawaited(
        onOpenGitDiff(
          relativePath: child.path,
          area: child.area,
          scope: .file,
          preview: true,
        ),
      ),
    );
  }
}

class const _SubmoduleFeedbackRow({
  required final int depth,
  required final String message,
  final String? tooltip,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = Text(
      message,
      maxLines: 1,
      overflow: .ellipsis,
      style: Theme.of(context).textTheme.labelSmall
          ?.copyWith(color: AleraTokens.foregroundFaint),
    );
    return Padding(
      padding: EdgeInsets.only(
        left: AleraTokens.space8 + (depth * AleraTokens.space12) + 16,
        right: AleraTokens.space8,
        top: AleraTokens.space4,
        bottom: AleraTokens.space4,
      ),
      child: tooltip == null ? text : Tooltip(message: tooltip!, child: text),
    );
  }
}
