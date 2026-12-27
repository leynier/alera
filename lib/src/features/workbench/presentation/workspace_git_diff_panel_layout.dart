part of 'workspace_git_diff_panel.dart';

extension on _WorkspaceGitDiffPanelState {
  Widget _buildScrollablePanel({
    required AsyncValue<WorkspaceSourceControlState> state,
    required AiAssistSettings aiAssistSettings,
  }) {
    return CustomScrollView(
      slivers: <Widget>[
        SliverToBoxAdapter(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: <Widget>[
              _SourceControlToolbar(
                messageController: _messageController,
                messageFocusNode: _messageFocusNode,
                filterController: _filterController,
                viewMode: widget.viewMode,
                groupMode: widget.groupMode,
                state: state,
                aiAssistSettings: aiAssistSettings,
                generatingCommitMessage: _generatingCommitMessage,
                allCollapsed: _allVisibleNodesCollapsed(state.asData?.value),
                filterVisible: _isFilterVisible,
                sourceControlRootLabel: widget.sourceControlScope.relativeRoot,
                onGenerateCommitMessage: () =>
                    unawaited(_generateCommitMessage()),
                onCancelGenerateCommitMessage: _cancelGenerateCommitMessage,
                onFilterChanged: _markDirty,
                onToggleFilter: _toggleFilterVisibility,
                onRefresh: () => unawaited(_refresh()),
                onClearSourceControlRoot: widget.onClearSourceControlRoot,
                onToggleCollapseAll: () =>
                    _toggleAllVisibleNodes(state.asData?.value),
                onViewModeChanged: widget.onViewModeChanged,
                onGroupModeChanged: widget.onGroupModeChanged,
                onOpenAll: () => unawaited(
                  _openGitDiff(
                    scope: .all,
                    gitDiffRoot: widget.sourceControlScope.relativeRoot,
                  ),
                ),
                onPrimaryAction: (action) =>
                    unawaited(_runToolbarAction(action)),
                onSelectMenuAction: (action) =>
                    unawaited(_handleMenuAction(action)),
                onSelectBranch: () => unawaited(_openBranchSwitcher()),
              ),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              WorkspaceAgentCommentDraftScope(workspaceId: widget.workspace.id),
            ],
          ),
        ),
        SliverFillRemaining(
          hasScrollBody: true,
          child: LayoutBuilder(
            builder: (context, constraints) {
              return Column(
                children: <Widget>[
                  Expanded(child: _buildChangesList(state)),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: math.min(
                        constraints.maxHeight,
                        math.max(
                          AleraTokens.sidebarHeaderHeight +
                              (_historyCollapsed ? 1.0 : AleraTokens.space6),
                          constraints.maxHeight * 0.55,
                        ),
                      ),
                    ),
                    child: _GitHistoryPanel(
                      state: _historyPanelState,
                      collapsed: _historyCollapsed,
                      onToggle: _toggleGitHistory,
                      onRefresh: _refreshGitHistory,
                      onLoadCommitFiles: _loadCommitFiles,
                      onOpenCommit: _openCommitDiff,
                      onOpenCommitFile: _openCommitFile,
                      onCopyCommitText: _copyCommitText,
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      ],
    );
  }

  /// The groups the filter shows. Sorting thousands of files into groups and
  /// folders is done once per status, not once per rebuild.
  List<GitChangeGroup> _groupsFor(GitStatusResult status) {
    return _visibleGroups.read(
      status,
      query: _filterController.text.trim().toLowerCase(),
      groupMode: widget.groupMode,
      compute: () {
        final visible = _filteredStatus(status);
        return widget.groupMode == GitDiffGroupMode.unified
            ? GitChangeGroup.unifiedFromEntries(visible.entries)
            : visible.effectiveGroups;
      },
    );
  }

  Widget _buildChangesList(AsyncValue<WorkspaceSourceControlState> state) {
    var sections = const <_GitChangeSection>[];
    final list = state.when(
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (error, _) => _GitDiffMessage(message: _messageFor(error)),
      data: (data) {
        sections = <_GitChangeSection>[
          for (final group in _groupsFor(data.status))
            if (group.entries.isNotEmpty)
              _GitChangeSection.of(
                group,
                viewMode: widget.viewMode,
                collapsedSections: _collapsedSections,
                collapsedTreeNodes: _collapsedTreeNodes,
              ),
        ];
        if (sections.isEmpty) {
          return _GitDiffMessage(
            message: _filterController.text.trim().isEmpty
                ? 'No changes'
                : 'No files match the current filter',
          );
        }
        final filtered = _filterController.text.trim().isNotEmpty;
        return _GitDiffGroups(
          workspaceId: widget.workspace.id,
          sections: sections,
          workspacePath: widget.sourceControlScope.path,
          viewMode: widget.viewMode,
          busy: data.isBusy,
          collapsedTreeNodes: _collapsedTreeNodes,
          expandedSubmodules: _expandedSubmodules,
          onToggleSection: _toggleSectionCollapsed,
          onToggleTreeNode: _toggleTreeNodeCollapsed,
          onToggleSubmodule: _toggleSubmodule,
          onOpenGitDiff: _openGitDiff,
          onOpenFile: widget.onOpenFile == null ? null : _openWorkspaceFile,
          onComment: _commentOnChange,
          onRevealInExplorer: _revealInExplorer,
          onStage: _stageEntry,
          onUnstage: _unstageEntry,
          onDiscard: _discardEntry,
          onStageArea: filtered ? _stageVisible : _stageArea,
          onUnstageArea: filtered ? _unstageVisible : _unstageArea,
          onDiscardArea: filtered
              ? _discardVisible
              : _discardAreaWithConfirmation,
          onStagePath: filtered ? (path) => _stageVisible(null, path) : _stage,
          onUnstagePath: filtered
              ? (path) => _unstageVisible(null, path)
              : _unstage,
          onDiscardPath: filtered
              ? (path) => _discardVisible(null, path)
              : _discard,
        );
      },
    );
    return _ChangesListFocus(
      workspacePath: widget.sourceControlScope.path,
      sections: sections,
      child: list,
    );
  }
}

class _VisibleGroupsCache {
  GitStatusResult? _status;
  String? _query;
  GitDiffGroupMode? _groupMode;
  List<GitChangeGroup> _groups = const <GitChangeGroup>[];

  List<GitChangeGroup> read(
    GitStatusResult status, {
    required String query,
    required GitDiffGroupMode groupMode,
    required List<GitChangeGroup> Function() compute,
  }) {
    if (!identical(status, _status) ||
        query != _query ||
        groupMode != _groupMode) {
      _groups = compute();
      _status = status;
      _query = query;
      _groupMode = groupMode;
    }
    return _groups;
  }
}
