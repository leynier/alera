import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/features/runs/domain/run_cleanup.dart';
import 'package:alera/src/features/runs/domain/run_error_messages.dart';
import 'package:material_ui/material_ui.dart';

class RunCleanupReviewPanel extends StatefulWidget {
  const RunCleanupReviewPanel({
    super.key,
    required this.status,
    required this.now,
    required this.onBack,
    required this.onRefresh,
    required this.onApply,
    required this.onOpenWorkspace,
    this.busy = false,
    this.error,
    this.onAbandon,
    this.abandonPending = false,
  });
  final RunCleanupStatus status;
  final DateTime now;
  final VoidCallback onBack;
  final VoidCallback onRefresh;
  final ValueChanged<bool> onApply;
  final ValueChanged<String> onOpenWorkspace;
  final bool busy;
  final Object? error;
  final VoidCallback? onAbandon;
  final bool abandonPending;
  @override
  State<RunCleanupReviewPanel> createState() => _RunCleanupReviewPanelState();
}

class _RunCleanupReviewPanelState extends State<RunCleanupReviewPanel> {
  bool _confirmed = false;
  @override
  void didUpdateWidget(RunCleanupReviewPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.status.preview.id != widget.status.preview.id ||
        oldWidget.status.preview.digest != widget.status.preview.digest) {
      _confirmed = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final status = widget.status;
    final preview = status.preview;
    final fresh = status.state == RunCleanupState.preview;
    final completed = status.state == RunCleanupState.retired;
    final abandoned = status.state == RunCleanupState.abandoned;
    final retry = status.state == RunCleanupState.attention;
    final expired = !widget.now.isBefore(preview.expiresAt);
    final canApply =
        !widget.busy &&
        !widget.abandonPending &&
        !abandoned &&
        !completed &&
        (!fresh || (_confirmed && preview.canConfirm(widget.now)));
    final heading = switch (status.state) {
      RunCleanupState.preview => 'Review Cleanup',
      RunCleanupState.applying => 'Cleanup In Progress',
      RunCleanupState.attention => 'Cleanup Needs Attention',
      RunCleanupState.retired => 'Cleanup Complete',
      RunCleanupState.abandoned => 'Cleanup Abandoned',
    };
    return FocusTraversalGroup(
      child: ListView.builder(
        padding: const EdgeInsets.all(AleraTokens.space16),
        itemCount: preview.items.length + 2,
        itemBuilder: (context, index) {
          if (index == 0) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                TextButton(
                  onPressed: widget.busy ? null : widget.onBack,
                  child: const Text('Back To Resources'),
                ),
                Text(heading, style: Theme.of(context).textTheme.titleLarge),
                const SizedBox(height: AleraTokens.space12),
                Text(
                  abandoned
                      ? 'Remaining workspaces and branches are preserved. Already retired resources stay retired. Return to resources for a new preview of the current Git state.'
                      : completed
                      ? 'The selected workspaces were retired. Run history and result evidence remain available.'
                      : 'Cleanup removes the selected worktrees and their tabs. Only branches explicitly marked below will be deleted. Run history and result evidence are retained.',
                ),
                const SizedBox(height: AleraTokens.space12),
                Wrap(
                  spacing: AleraTokens.space8,
                  runSpacing: AleraTokens.space8,
                  children: [
                    AleraBadge(
                      label:
                          '${status.retiredWorkspaceIds.length}/${preview.items.length} Retired',
                    ),
                    if (!abandoned)
                      AleraBadge(
                        label:
                            '${preview.items.where((item) => item.removeBranch).length} Branches To Delete',
                      ),
                  ],
                ),
                const SizedBox(height: AleraTokens.space12),
                Text(
                  'Confirmation',
                  style: Theme.of(context).textTheme.labelLarge,
                ),
                SelectableText(preview.id, style: AleraTokens.monoCompactStyle),
                if (fresh && expired)
                  const Text(
                    'This preview expired. Return to resources and prepare a new preview.',
                  ),
                if (fresh && preview.items.any((item) => item.blocked))
                  const Text(
                    'Some worktrees are dirty, locked or in a Git operation. Inspect them before preparing a new preview.',
                  ),
                if (retry)
                  const Text(
                    'Resolve the reported issue, then retry this same selection. Active processes will not be stopped for you.',
                  ),
                if (status.state == RunCleanupState.applying)
                  const Text(
                    'This selection is already confirmed. Refresh its status, or continue the same operation if its response was interrupted.',
                  ),
                if (status.error != null)
                  SelectableText(
                    status.error!,
                    style: const TextStyle(color: AleraTokens.error),
                  ),
                if (widget.error != null)
                  SelectableText(
                    runErrorMessage(widget.error!),
                    style: const TextStyle(color: AleraTokens.error),
                  ),
                const SizedBox(height: AleraTokens.space16),
              ],
            );
          }
          if (index == preview.items.length + 1) {
            return Padding(
              padding: const EdgeInsets.only(top: AleraTokens.space16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (fresh)
                    MergeSemantics(
                      child: Row(
                        children: [
                          AleraCheckbox(
                            key: const ValueKey<String>('runCleanupConfirm'),
                            value: _confirmed,
                            enabled:
                                !widget.busy && preview.canConfirm(widget.now),
                            onChanged: (value) =>
                                setState(() => _confirmed = value),
                          ),
                          const SizedBox(width: AleraTokens.space8),
                          const Expanded(child: Text('Confirm this selection')),
                        ],
                      ),
                    ),
                  const SizedBox(height: AleraTokens.space8),
                  if (retry && widget.onAbandon != null) ...[
                    const Text(
                      'If this preview is obsolete, abandon cleanup to release intact remaining resources. No files are deleted. Existing Git removal receipts must be reconciled first.',
                    ),
                    const SizedBox(height: AleraTokens.space8),
                  ],
                  Wrap(
                    spacing: AleraTokens.space8,
                    runSpacing: AleraTokens.space8,
                    children: [
                      TextButton(
                        onPressed: widget.busy ? null : widget.onRefresh,
                        child: const Text('Refresh'),
                      ),
                      if (retry && widget.onAbandon != null)
                        OutlinedButton(
                          onPressed: widget.busy ? null : widget.onAbandon,
                          child: Text(
                            widget.abandonPending
                                ? 'Retry Abandonment'
                                : 'Abandon Cleanup',
                          ),
                        ),
                      if (!completed && !abandoned)
                        FilledButton(
                          key: const ValueKey<String>('runCleanupApply'),
                          onPressed: canApply
                              ? () => widget.onApply(retry)
                              : null,
                          style: FilledButton.styleFrom(
                            backgroundColor: AleraTokens.error,
                            foregroundColor: AleraTokens.onError,
                          ),
                          child: Text(
                            widget.busy
                                ? (widget.abandonPending
                                      ? 'Abandoning…'
                                      : 'Cleaning…')
                                : fresh
                                ? 'Apply Cleanup'
                                : retry
                                ? 'Retry Cleanup'
                                : 'Continue Cleanup',
                          ),
                        ),
                    ],
                  ),
                ],
              ),
            );
          }
          final item = preview.items[index - 1];
          final retired = status.retiredWorkspaceIds.contains(item.identity.id);
          return Padding(
            key: ValueKey(item.identity.id),
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  item.identity.name,
                  style: Theme.of(context).textTheme.titleSmall,
                ),
                Text(
                  item.identity.taskId == null
                      ? 'Integration Workspace'
                      : 'Task Attempt ${item.identity.attempt}',
                ),
                const SizedBox(height: AleraTokens.space8),
                SelectableText(
                  item.identity.path,
                  style: AleraTokens.monoCompactStyle,
                ),
                Text(
                  retired
                      ? 'Retired'
                      : abandoned
                      ? 'Retained'
                      : item.removeBranch
                      ? 'Delete Branch'
                      : 'Keep Branch',
                ),
                SelectableText(
                  item.identity.branch,
                  style: AleraTokens.monoCompactStyle,
                ),
                Text(
                  'Reviewed HEAD',
                  style: Theme.of(context).textTheme.labelMedium,
                ),
                SelectableText(
                  item.headSha,
                  style: AleraTokens.monoCompactStyle,
                ),
                Text(
                  'Base SHA',
                  style: Theme.of(context).textTheme.labelMedium,
                ),
                SelectableText(
                  item.identity.baseSha,
                  style: AleraTokens.monoCompactStyle,
                ),
                if (item.locked) const Text('Worktree is locked.'),
                if (item.operationInProgress)
                  const Text('A Git operation is in progress.'),
                if (item.dirty) ...[
                  const Text(
                    'Uncommitted, untracked or ignored files are present.',
                  ),
                  for (final path in item.changedPaths.take(8))
                    SelectableText(path, style: AleraTokens.monoCompactStyle),
                  if (item.pathsTruncated || item.changedPaths.length > 8)
                    const Text(
                      'More changed paths exist. Open the workspace to inspect all changes.',
                    ),
                ],
                if (!retired)
                  TextButton(
                    onPressed: widget.busy
                        ? null
                        : () => widget.onOpenWorkspace(item.identity.id),
                    child: const Text('Open Workspace'),
                  ),
                const Divider(color: AleraTokens.borderSubtle),
              ],
            ),
          );
        },
      ),
    );
  }
}
