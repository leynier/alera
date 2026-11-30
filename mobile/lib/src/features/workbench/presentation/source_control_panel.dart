import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/errors/action_failure_feedback.dart';
import 'package:alera_mobile/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_notice.dart';
import 'package:alera_mobile/src/design_system/icons/alera_file_icon.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_section_header.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_panels.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/menus/alera_action_sheet.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_action_error_message.dart';
import 'package:alera_mobile/src/features/workbench/application/explorer_preferences_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_view_prefs_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/source_control_actions_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/source_control_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/source_control_view_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/domain/source_control_rows.dart';
import 'package:alera_mobile/src/features/workbench/presentation/source_control_branch_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/source_control_commands.dart';
import 'package:alera_mobile/src/features/workbench/presentation/source_control_commit_composer.dart';
import 'package:alera_mobile/src/features/workbench/presentation/source_control_header.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_diff_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_path_display.dart';
import 'package:alera_mobile/src/features/workspace_agent_comments/presentation/workspace_agent_comment_queue.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

part 'source_control_panel_rows.dart';

enum _SourceControlViewOption { viewMode, groupMode, collapseAll }

class const SourceControlPanel({
  super.key,
  required final String hostId,
  required final String workspaceId,
  final ValueChanged<String>? onOpenTab,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(
      sourceControlControllerProvider(hostId, workspaceId),
    );
    final writing =
        ref.watch(
          sourceControlActionsControllerProvider(hostId, workspaceId),
        ) !=
        null;
    void reload() => unawaited(
      ref
          .read(sourceControlControllerProvider(hostId, workspaceId).notifier)
          .reload(),
    );
    final client = ref.watch(workspaceClientProvider(hostId)).value;
    final savedRoot = ref
        .watch(explorerPreferencesControllerProvider(hostId, workspaceId))
        .value
        ?.sourceControlRoot;
    final root = client is MobileWorkspacePanelsClient
        ? activeSourceControlRoot(
            client as MobileWorkspacePanelsClient,
            savedRoot,
          )
        : '';
    final snapshot = state.value;
    if (snapshot == null) {
      return switch (state) {
        AsyncError(:final error) => AleraEmptyState(
          icon: AleraIcons.gitCompare,
          message: runtimeActionErrorMessage(error),
          action: FilledButton(onPressed: reload, child: const Text('Retry')),
        ),
        _ => const Center(child: CircularProgressIndicator()),
      };
    }
    return Column(
      children: <Widget>[
        if (root.isNotEmpty)
          _SourceControlRootBar(
            relativeRoot: root,
            onClear: () => ref
                .read(
                  explorerPreferencesControllerProvider(
                    hostId,
                    workspaceId,
                  ).notifier,
                )
                .setSourceControlRoot(null),
          ),
        if (state.isLoading || writing)
          const LinearProgressIndicator(minHeight: 2),
        if (state.error case final error? when !state.isLoading)
          Padding(
            padding: AleraTokens.contentPadding,
            child: AleraNotice(
              icon: AleraIcons.warning,
              message:
                  'Could not refresh source control: '
                  '${runtimeActionErrorMessage(error)}',
              action: TextButton(onPressed: reload, child: const Text('Retry')),
            ),
          ),
        WorkspaceAgentCommentQueue(
          hostId: hostId,
          workspaceId: workspaceId,
          onOpenTab: onOpenTab,
        ),
        Expanded(
          child: _Body(
            hostId: hostId,
            workspaceId: workspaceId,
            snapshot: snapshot,
            onRefresh: reload,
            busy: writing,
            relativeRoot: root,
            onOpenTab: onOpenTab,
          ),
        ),
      ],
    );
  }
}

/// Names the nested repository in use, the phone counterpart of the desktop
/// Source Control toolbar's Clear Source Control Root button.
class const _SourceControlRootBar({
  required final String relativeRoot,
  required final VoidCallback onClear,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Padding(
        padding: const EdgeInsets.only(
          left: AleraTokens.space16,
          right: AleraTokens.space8,
        ),
        child: Row(
          children: <Widget>[
            const Icon(
              AleraIcons.gitBranch,
              size: 16,
              color: AleraTokens.foregroundMuted,
            ),
            const SizedBox(width: AleraTokens.space8),
            Expanded(
              child: Text(
                'Source control root: $relativeRoot',
                maxLines: 1,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
            TextButton(onPressed: onClear, child: const Text('Clear')),
          ],
        ),
      ),
    );
  }
}

class const _Body({
  required final String hostId,
  required final String workspaceId,
  required final MobileGitStatusSnapshot snapshot,
  required final VoidCallback onRefresh,
  required final bool busy,
  final String relativeRoot = '',
  final ValueChanged<String>? onOpenTab,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final writesEnabled = snapshot.writable && relativeRoot.isEmpty;
    final refreshAction = TextButton(
      onPressed: onRefresh,
      child: const Text('Refresh'),
    );
    if (!snapshot.isRepository) {
      return AleraEmptyState(
        icon: AleraIcons.gitBranch,
        title: 'No repository',
        message: 'This workspace is not a Git repository.',
        action: refreshAction,
      );
    }
    if (snapshot.entries.isEmpty && !snapshot.writable) {
      return AleraEmptyState(
        icon: AleraIcons.check,
        title: 'Clean working tree',
        message: snapshot.branch == null
            ? 'There are no local changes.'
            : 'There are no local changes on ${snapshot.branch}.',
        action: refreshAction,
      );
    }
    final runner = SourceControlCommandRunner(
      context: context,
      ref: ref,
      hostId: hostId,
      workspaceId: workspaceId,
    );
    // Shared with the desktop through the runtime view prefs; an older host
    // without them keeps the desktop defaults.
    final prefs = ref.watch(mobileViewPrefsControllerProvider(hostId)).value;
    final viewMode = prefs?.gitDiffViewMode ?? MobileGitDiffViewMode.tree;
    final groupMode = prefs?.gitDiffGroupMode ?? MobileGitDiffGroupMode.byArea;
    final viewProvider = sourceControlViewControllerProvider(
      hostId,
      workspaceId,
    );
    final view = ref.watch(viewProvider);
    final viewNotifier = ref.read(viewProvider.notifier);
    final sections = sourceControlSections(
      filterSourceControlChanges(snapshot.entries, view.filter),
      groupMode,
    );
    final rows = sourceControlRows(
      sections,
      viewMode: viewMode,
      collapsedKeys: view.collapsedKeys,
    );
    final collapsibleKeys = sourceControlCollapsibleKeys(
      sections,
      viewMode: viewMode,
    );
    return RefreshIndicator(
      onRefresh: () async => onRefresh(),
      child: ListView.builder(
        physics: const AlwaysScrollableScrollPhysics(),
        padding: const EdgeInsets.only(bottom: AleraTokens.space24),
        itemCount: rows.length + 1,
        itemBuilder: (context, index) {
          if (index == 0) {
            return _Header(
              hostId: hostId,
              workspaceId: workspaceId,
              snapshot: snapshot,
              busy: busy,
              writesEnabled: writesEnabled,
              nestedRoot: relativeRoot.isNotEmpty,
              runner: runner,
              onRefresh: onRefresh,
              view: view,
              onToggleFilter: viewNotifier.toggleFilterVisible,
              onFilterChanged: viewNotifier.setFilter,
              onShowViewOptions: () => unawaited(
                _showViewOptions(
                  context,
                  ref,
                  viewMode: viewMode,
                  groupMode: groupMode,
                  allCollapsed:
                      collapsibleKeys.isNotEmpty &&
                      collapsibleKeys.every(view.collapsedKeys.contains),
                  onToggleAllCollapsed: () =>
                      viewNotifier.toggleAllCollapsed(collapsibleKeys),
                ),
              ),
              noMatches: sections.isEmpty && snapshot.entries.isNotEmpty,
            );
          }
          return switch (rows[index - 1]) {
            SourceControlSectionRow(:final section) => _SectionRow(
              section: section,
              collapsed: view.collapsedKeys.contains(section.key),
              onTap: () => viewNotifier.toggleCollapsed(section.key),
            ),
            SourceControlDirectoryRow(
              :final name,
              :final nodeKey,
              :final depth,
              :final fileCount,
            ) =>
              _DirectoryRow(
                name: name,
                depth: depth,
                fileCount: fileCount,
                collapsed: view.collapsedKeys.contains(nodeKey),
                onTap: () => viewNotifier.toggleCollapsed(nodeKey),
              ),
            SourceControlFileRow(
              :final change,
              :final depth,
              :final showParent,
            ) =>
              _ChangeRow(
                change: change,
                depth: depth,
                showParent: showParent,
                showStageToggle: writesEnabled,
                onToggleStaged: writesEnabled && !busy
                    ? () => toggleSourceControlChange(runner, change)
                    : null,
                onLongPress: writesEnabled && !busy
                    ? () => showSourceControlChangeActions(runner, change)
                    : null,
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => WorkspaceDiffViewerScreen(
                      hostId: hostId,
                      workspaceId: workspaceId,
                      change: change,
                      relativeRoot: relativeRoot,
                      writesEnabled: writesEnabled,
                      onOpenTab: onOpenTab,
                    ),
                  ),
                ),
              ),
          };
        },
      ),
    );
  }

  Future<void> _showViewOptions(
    BuildContext context,
    WidgetRef ref, {
    required MobileGitDiffViewMode viewMode,
    required MobileGitDiffGroupMode groupMode,
    required bool allCollapsed,
    required VoidCallback onToggleAllCollapsed,
  }) async {
    final messenger = ScaffoldMessenger.of(context);
    final prefs = ref.read(mobileViewPrefsControllerProvider(hostId).notifier);
    final tree = viewMode == MobileGitDiffViewMode.tree;
    final byArea = groupMode == MobileGitDiffGroupMode.byArea;
    final choice = await showAleraActionSheet<_SourceControlViewOption>(
      context,
      entries: <AleraActionSheetEntry<_SourceControlViewOption>>[
        AleraActionSheetEntry<_SourceControlViewOption>(
          value: .viewMode,
          label: tree ? 'Show Flat List' : 'Show Tree',
          leading: Icon(tree ? AleraIcons.listView : AleraIcons.treeView),
        ),
        AleraActionSheetEntry<_SourceControlViewOption>(
          value: .groupMode,
          label: byArea ? 'Show All Changes' : 'Group By Staged State',
          leading: Icon(byArea ? AleraIcons.ungrouped : AleraIcons.groupByArea),
        ),
        AleraActionSheetEntry<_SourceControlViewOption>(
          value: .collapseAll,
          label: allCollapsed ? 'Expand All' : 'Collapse All',
          leading: Icon(
            allCollapsed ? AleraIcons.expandAll : AleraIcons.collapseAll,
          ),
        ),
      ],
    );
    try {
      switch (choice) {
        case _SourceControlViewOption.viewMode:
          await prefs.setGitDiffViewMode(
            tree ? MobileGitDiffViewMode.flat : MobileGitDiffViewMode.tree,
          );
        case _SourceControlViewOption.groupMode:
          await prefs.setGitDiffGroupMode(
            byArea
                ? MobileGitDiffGroupMode.unified
                : MobileGitDiffGroupMode.byArea,
          );
        case _SourceControlViewOption.collapseAll:
          onToggleAllCollapsed();
        case null:
          break;
      }
    } on Object catch (error, stackTrace) {
      showActionFailure(
        messenger,
        action: 'change the view',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }
}

class const _Header({
  required final String hostId,
  required final String workspaceId,
  required final MobileGitStatusSnapshot snapshot,
  required final bool busy,
  required final bool writesEnabled,
  required final bool nestedRoot,
  required final SourceControlCommandRunner runner,
  required final VoidCallback onRefresh,
  required final SourceControlViewState view,
  required final VoidCallback onToggleFilter,
  required final ValueChanged<String> onFilterChanged,
  required final VoidCallback onShowViewOptions,
  required final bool noMatches,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        if (!snapshot.writable)
          const Padding(
            padding: AleraTokens.contentPadding,
            child: AleraNotice(
              icon: AleraIcons.info,
              message: 'Update the paired Alera runtime to stage and commit from mobile.',
            ),
          )
        else if (nestedRoot)
          const Padding(
            padding: AleraTokens.contentPadding,
            child: AleraNotice(
              icon: AleraIcons.info,
              message: 'Clear the nested source control root to stage and commit from mobile.',
            ),
          ),
        Row(
          children: <Widget>[
            Expanded(
              child: SourceControlHeader(
                snapshot: snapshot,
                onBranchTap: writesEnabled && !busy
                    ? () =>
                          showSourceControlBranchSheet(runner, snapshot.branch)
                    : null,
                onMoreActions: writesEnabled && !busy
                    ? () => showSourceControlCommandSheet(
                        runner,
                        snapshot,
                        SourceControlCommand.menu,
                      )
                    : null,
              ),
            ),
            AleraIconButton(
              tooltip: view.filterVisible ? 'Hide File Filter' : 'Filter Files',
              icon: AleraIcons.filter,
              iconColor: view.filterVisible
                  ? AleraTokens.foreground
                  : AleraTokens.foregroundMuted,
              onPressed: onToggleFilter,
            ),
            AleraIconButton(
              tooltip: 'View Options',
              icon: AleraIcons.tune,
              onPressed: onShowViewOptions,
            ),
            AleraIconButton(
              tooltip: 'Refresh',
              icon: AleraIcons.refresh,
              onPressed: busy ? null : onRefresh,
            ),
            const SizedBox(width: AleraTokens.space8),
          ],
        ),
        if (writesEnabled)
          SourceControlCommitComposer(
            hostId: hostId,
            workspaceId: workspaceId,
            snapshot: snapshot,
            busy: busy,
          ),
        if (snapshot.entries.isEmpty)
          AleraEmptyState(
            icon: AleraIcons.check,
            title: 'Clean working tree',
            message: snapshot.branch == null
                ? 'There are no local changes.'
                : 'There are no local changes on ${snapshot.branch}.',
          ),
        if (view.filterVisible)
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space16,
            ),
            child: AleraSearchField(
              hintText: 'Filter files…',
              initialValue: view.filter,
              autofocus: true,
              onChanged: onFilterChanged,
            ),
          ),
        if (noMatches)
          const Padding(
            padding: AleraTokens.contentPadding,
            child: Text('No changed files match the filter.'),
          ),
      ],
    );
  }
}
