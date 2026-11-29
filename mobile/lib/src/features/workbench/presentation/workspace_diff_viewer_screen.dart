import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/errors/user_facing_error_message.dart';
import 'package:alera_mobile/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_panels.dart';
import 'package:alera_mobile/src/features/workbench/application/source_control_actions_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/source_control_commands.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_path_display.dart';
import 'package:alera_mobile/src/features/workspace_agent_comments/presentation/workspace_agent_comment_composer.dart';
import 'package:alera_mobile/src/features/workspace_agent_comments/presentation/workspace_agent_comment_queue.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const WorkspaceDiffViewerScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final MobileGitChange change,
  final String relativeRoot = '',
  final bool writesEnabled = true,
  final ValueChanged<String>? onOpenTab,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final openTab = onOpenTab;
    return Scaffold(
      appBar: AppBar(
        title: Text(workspaceFileBaseName(change.path), overflow: .ellipsis),
        actions: <Widget>[
          if (writesEnabled &&
              (change.canStage || change.canUnstage || change.canDiscard))
            Consumer(
              builder: (context, ref, _) {
                final busy =
                    ref.watch(
                      sourceControlActionsControllerProvider(
                        hostId,
                        workspaceId,
                      ),
                    ) !=
                    null;
                return AleraIconButton(
                  tooltip: 'File Actions',
                  icon: AleraIcons.more,
                  onPressed: busy ? null : () => _showActions(context, ref),
                );
              },
            ),
        ],
      ),
      body: Column(
        children: <Widget>[
          WorkspaceAgentCommentQueue(
            hostId: hostId,
            workspaceId: workspaceId,
            onOpenTab: openTab == null
                ? null
                : (tabId) {
                    openTab(tabId);
                    Navigator.of(context).maybePop();
                  },
          ),
          Expanded(
            child: FutureBuilder<MobileGitDiffFile>(
              future: _load(ref),
              builder: (context, snapshot) {
                if (snapshot.hasError) {
                  return Center(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        userFacingErrorMessage(snapshot.error),
                        textAlign: .center,
                      ),
                    ),
                  );
                }
                final diff = snapshot.data;
                if (diff == null) {
                  return const Center(child: CircularProgressIndicator());
                }
                if (diff.isBinary) {
                  return const Center(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        'Binary file differences cannot be previewed.',
                      ),
                    ),
                  );
                }
                return ListView.builder(
                  padding: AleraTokens.contentPadding,
                  itemCount: diff.lines.length + (diff.truncated ? 1 : 0),
                  itemBuilder: (context, index) {
                    if (diff.truncated && index == 0) {
                      return Padding(
                        padding: const EdgeInsets.only(
                          bottom: AleraTokens.space8,
                        ),
                        child: Text(
                          'Diff truncated.',
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      );
                    }
                    final lineIndex = diff.truncated ? index - 1 : index;
                    final line = diff.lines[lineIndex];
                    return _DiffLine(
                      line: line,
                      onComment: () => unawaited(
                        composeWorkspaceAgentDiffLineComment(
                          context,
                          ref,
                          hostId: hostId,
                          workspaceId: workspaceId,
                          file: diff,
                          lineIndex: lineIndex,
                        ),
                      ),
                    );
                  },
                );
              },
            ),
          ),
        ],
      ),
    );
  }

  /// A successful write changes which side of the index this diff shows, so
  /// the screen returns to the refreshed list instead of showing stale lines.
  Future<void> _showActions(BuildContext context, WidgetRef ref) async {
    final changed = await showSourceControlChangeActions(
      SourceControlCommandRunner(
        context: context,
        ref: ref,
        hostId: hostId,
        workspaceId: workspaceId,
      ),
      change,
    );
    if (changed && context.mounted) {
      Navigator.of(context).maybePop();
    }
  }

  Future<MobileGitDiffFile> _load(WidgetRef ref) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (client case final MobileWorkspacePanelsClient panels) {
      return panels.gitDiff(
        workspaceId: workspaceId,
        path: change.path,
        area: change.area,
        relativeRoot: relativeRoot,
      );
    }
    throw UnsupportedError(
      'Update the paired Alera runtime to review source control diffs.',
    );
  }
}

class const _DiffLine({
  required final MobileGitDiffLine line,
  required final VoidCallback onComment,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Semantics(
      button: true,
      label: 'Comment on Line',
      child: GestureDetector(
        behavior: .translucent,
        onLongPress: onComment,
        child: ColoredBox(
          color: switch (line.kind) {
            'addition' => AleraTokens.success.withValues(alpha: 0.2),
            'deletion' => AleraTokens.error.withValues(alpha: 0.2),
            'hunk' => AleraTokens.accentSubtle,
            _ => Colors.transparent,
          },
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space2),
            child: Text(line.text, style: AleraTokens.monoStyle),
          ),
        ),
      ),
    );
  }
}
