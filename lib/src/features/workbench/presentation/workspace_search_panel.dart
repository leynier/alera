import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/presentation/workbench_scrollable_actions.dart';
import 'package:alera/src/features/workbench/application/workspace_search_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_search_reveal.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/rust/api/workspace_search.dart' as native;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;

part 'workspace_search_panel_feedback.dart';
part 'workspace_search_panel_inputs.dart';
part 'workspace_search_panel_results.dart';
part 'workspace_search_panel_toolbar.dart';
part 'workspace_search_panel_widgets.dart';

class const WorkspaceSearchMatchTarget({
  required final String relativePath,
  required final int line,
  required final int column,
  required final int matchLength,
});

class const WorkspaceSearchPanel({
  super.key,
  required final Workspace workspace,
  required final ValueChanged<WorkspaceSearchMatchTarget> onOpenMatch,
  final bool? viewAsTree,
  final bool? includeIgnored,
  final ValueChanged<bool>? onSetViewAsTree,
  final ValueChanged<bool>? onSetIncludeIgnored,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceSearchPanel> createState() =>
      _WorkspaceSearchPanelState();
}

class _WorkspaceSearchPanelState extends ConsumerState<WorkspaceSearchPanel> {
  late final TextEditingController _queryController;
  late final TextEditingController _replacementController;
  late final TextEditingController _includeController;
  late final TextEditingController _excludeController;
  final FocusNode _queryFocusNode = FocusNode(
    debugLabel: 'WorkspaceSearchQuery',
  );
  final FocusNode _replacementFocusNode = FocusNode(
    debugLabel: 'WorkspaceSearchReplacement',
  );
  bool _replaceVisible = false;
  bool _detailsVisible = false;
  String? _initializedOptionalSectionsWorkspaceId;
  native.WorkspaceSearchResult? _cachedCollapsibleResult;
  bool? _cachedCollapsibleViewAsTree;
  Set<String> _cachedCollapsibleNodeKeys = const <String>{};
  native.WorkspaceSearchResult? _cachedRowsResult;
  Set<String>? _cachedRowsCollapsedNodeKeys;
  bool? _cachedRowsViewAsTree;
  _SearchRows _cachedRows = const _SearchRows(<_SearchRow>[]);

  @override
  void initState() {
    super.initState();
    _queryController = TextEditingController();
    _replacementController = TextEditingController();
    _includeController = TextEditingController();
    _excludeController = TextEditingController();
    _scheduleViewPrefsSync();
    // A shortcut that opened this panel set the request before it mounted, so
    // the listener registered in build would never see it.
    final pending = ref.read(workspaceSearchRevealProvider);
    if (pending != null) {
      _replaceVisible = _replaceVisible || pending.replace;
      _handleReveal(pending);
    }
  }

  /// Focuses the query, or shows the replace row and focuses the replacement,
  /// for Find in Files and Replace in Files while the panel is already open.
  void _handleReveal(WorkspaceSearchRevealRequest request) {
    if (request.replace && !_replaceVisible) {
      setState(() => _replaceVisible = true);
    }
    final target = request.replace ? _replacementFocusNode : _queryFocusNode;
    // Deferred: this may run from initState, where providers cannot be
    // modified, and the replacement field mounts on the coming frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      ref.read(workspaceSearchRevealProvider.notifier).consume(request);
      target.requestFocus();
    });
  }

  @override
  void didUpdateWidget(WorkspaceSearchPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.viewAsTree != widget.viewAsTree ||
        oldWidget.includeIgnored != widget.includeIgnored ||
        oldWidget.workspace.id != widget.workspace.id) {
      _scheduleViewPrefsSync();
    }
  }

  /// The persisted view prefs are the source of truth, but the per-workspace
  /// controller still owns the search request. Providers cannot change while
  /// the tree builds, so the sync runs after the frame.
  void _scheduleViewPrefsSync() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      final controller = ref.read(
        workspaceSearchControllerProvider(widget.workspace.id).notifier,
      );
      if (widget.viewAsTree case final viewAsTree?) {
        controller.setViewAsTree(viewAsTree);
      }
      if (widget.includeIgnored case final includeIgnored?) {
        controller.setIncludeIgnored(widget.workspace.path, includeIgnored);
      }
    });
  }

  @override
  void dispose() {
    _queryController.dispose();
    _replacementController.dispose();
    _includeController.dispose();
    _excludeController.dispose();
    _queryFocusNode.dispose();
    _replacementFocusNode.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(workspaceSearchRevealProvider, (previous, request) {
      if (request != null) {
        _handleReveal(request);
      }
    });
    final provider = workspaceSearchControllerProvider(widget.workspace.id);
    final state = ref.watch(provider);
    _syncController(_queryController, state.query);
    _syncController(_replacementController, state.replacement);
    _syncController(_includeController, state.includePattern);
    _syncController(_excludeController, state.excludePattern);
    _initializeOptionalSections(state);
    final controller = ref.read(provider.notifier);
    final collapsibleNodeKeys = _collapsibleNodeKeysFor(state);
    final allResultsCollapsed =
        collapsibleNodeKeys.isNotEmpty &&
        collapsibleNodeKeys.every(state.collapsedResultNodeKeys.contains);
    final rows = _rowsFor(state);
    return CustomScrollView(
      slivers: <Widget>[
        SliverToBoxAdapter(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: <Widget>[
              _SearchToolbar(
                state: state,
                allResultsCollapsed: allResultsCollapsed,
                onRefresh: () =>
                    unawaited(controller.searchNow(widget.workspace.path)),
                onClear: controller.clearSearchResults,
                onToggleIncludeIgnored: () {
                  controller.toggleIncludeIgnored(widget.workspace.path);
                  widget.onSetIncludeIgnored?.call(
                    ref.read(provider).includeIgnored,
                  );
                },
                onToggleViewAsTree: () {
                  controller.toggleViewAsTree();
                  widget.onSetViewAsTree?.call(ref.read(provider).viewAsTree);
                },
                onToggleAllResultsCollapsed:
                    controller.toggleAllResultsCollapsed,
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  AleraTokens.space4,
                  AleraTokens.space8,
                  AleraTokens.space8,
                  AleraTokens.space8,
                ),
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: <Widget>[
                    _WorkspaceSearchInputs(
                      queryController: _queryController,
                      queryFocusNode: _queryFocusNode,
                      replacementController: _replacementController,
                      replacementFocusNode: _replacementFocusNode,
                      includeController: _includeController,
                      excludeController: _excludeController,
                      state: state,
                      replaceVisible: _replaceVisible,
                      detailsVisible: _detailsVisible,
                      canReplaceAll: _canReplaceAll(state),
                      onToggleReplace: _toggleReplacement,
                      onToggleDetails: _toggleDetails,
                      onQueryChanged: (value) =>
                          controller.setQuery(widget.workspace.path, value),
                      onQuerySubmitted: (_) => unawaited(
                        controller.searchNow(widget.workspace.path),
                      ),
                      onReplacementChanged: (value) => controller
                          .setReplacement(widget.workspace.path, value),
                      onIncludeChanged: (value) => controller.setIncludePattern(
                        widget.workspace.path,
                        value,
                      ),
                      onExcludeChanged: (value) => controller.setExcludePattern(
                        widget.workspace.path,
                        value,
                      ),
                      onToggleCaseSensitive: () =>
                          controller.toggleCaseSensitive(widget.workspace.path),
                      onToggleWholeWord: () =>
                          controller.toggleWholeWord(widget.workspace.path),
                      onToggleUseRegex: () =>
                          controller.toggleUseRegex(widget.workspace.path),
                      onTogglePreserveCase: () =>
                          controller.togglePreserveCase(widget.workspace.path),
                      onReplaceAll: () => unawaited(_replace(const <String>[])),
                    ),
                  ],
                ),
              ),
              _SearchSummary(state: state),
              if (state.error case final error?)
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space8,
                    0,
                    AleraTokens.space8,
                    AleraTokens.space8,
                  ),
                  child: Text(
                    error,
                    style: Theme.of(context).textTheme.bodySmall
                        ?.copyWith(color: AleraTokens.error),
                  ),
                ),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
            ],
          ),
        ),
        SliverFillRemaining(
          hasScrollBody: true,
          child: rows.items.isEmpty
              ? _SearchEmptyState(state: state)
              : ListView.builder(
                  primary: false,
                  itemCount: rows.items.length,
                  itemBuilder: (context, index) {
                    final item = rows.items[index];
                    return switch (item) {
                      _SearchDirectoryRow(
                        :final name,
                        :final path,
                        :final depth,
                        :final matchCount,
                      ) =>
                        _SearchDirectoryResultRow(
                          name: name,
                          matchCount: matchCount,
                          depth: depth,
                          collapsed: state.collapsedResultNodeKeys.contains(
                            workspaceSearchDirectoryNodeKey(path),
                          ),
                          onToggleCollapsed: () =>
                              controller.toggleResultNodeCollapsed(
                                workspaceSearchDirectoryNodeKey(path),
                              ),
                        ),
                      _SearchFileRow(:final file, :final depth) =>
                        _SearchFileResultRow(
                          file: file,
                          collapsed: state.collapsedResultNodeKeys.contains(
                            workspaceSearchFileNodeKey(file.relativePath),
                          ),
                          depth: depth,
                          showDirectory: !state.viewAsTree,
                          replacing: state.replacing,
                          onToggleCollapsed: () =>
                              controller.toggleResultNodeCollapsed(
                                workspaceSearchFileNodeKey(file.relativePath),
                              ),
                          onReplaceFile:
                              _replaceVisible &&
                                  workspaceSearchCanReplaceFile(state)
                              ? () => unawaited(
                                  _replace(
                                    file.matches.map((match) => match.id),
                                  ),
                                )
                              : null,
                        ),
                      _SearchMatchRow(
                        :final file,
                        :final match,
                        :final depth,
                      ) =>
                        _SearchMatchResultRow(
                          file: file,
                          match: match,
                          depth: depth,
                          replacing: state.replacing,
                          showReplacementPreview: _replaceVisible,
                          onOpen: () => widget.onOpenMatch(
                            WorkspaceSearchMatchTarget(
                              relativePath: file.relativePath,
                              line: match.line,
                              column: match.column,
                              matchLength: match.matchLength,
                            ),
                          ),
                          onReplace: _replaceVisible && _canReplace(state)
                              ? () => unawaited(_replace(<String>[match.id]))
                              : null,
                        ),
                    };
                  },
                ),
        ),
      ],
    );
  }

  bool _canReplace(WorkspaceSearchState state) {
    return state.hasQuery &&
        !state.loading &&
        !state.replacing &&
        (state.result?.totalMatches ?? 0) > 0;
  }

  bool _canReplaceAll(WorkspaceSearchState state) {
    return _canReplace(state) && state.result?.truncated != true;
  }

  Future<void> _replace(Iterable<String> matchIds) async {
    final provider = workspaceSearchControllerProvider(widget.workspace.id);
    try {
      final result = await ref
          .read(provider.notifier)
          .replaceMatches(
            workspacePath: widget.workspace.path,
            matchIds: matchIds,
            editorSessions: ref.read(editorSessionRegistryProvider),
          );
      if (!mounted) {
        return;
      }
      final conflictMessage = workspaceSearchReplaceConflictMessage(result);
      if (conflictMessage != null) {
        AleraToast.show(context, message: conflictMessage, tone: .error);
        return;
      }
      AleraToast.show(
        context,
        message:
            'Replaced ${result.matchesReplaced} ${result.matchesReplaced == 1 ? 'match' : 'matches'}.',
      );
    } catch (_) {
      final message = ref.read(provider).error;
      if (!mounted || message == null) {
        return;
      }
      AleraToast.show(context, message: message, tone: .error);
    }
  }

  void _syncController(TextEditingController controller, String value) {
    if (controller.text == value) {
      return;
    }
    controller.value = TextEditingValue(
      text: value,
      selection: .collapsed(offset: value.length),
    );
  }

  void _initializeOptionalSections(WorkspaceSearchState state) {
    if (_initializedOptionalSectionsWorkspaceId == widget.workspace.id) {
      return;
    }
    _replaceVisible = state.replacement.isNotEmpty;
    _detailsVisible =
        state.includePattern.isNotEmpty || state.excludePattern.isNotEmpty;
    _initializedOptionalSectionsWorkspaceId = widget.workspace.id;
  }

  void _toggleReplacement() {
    setState(() => _replaceVisible = !_replaceVisible);
  }

  void _toggleDetails() {
    setState(() => _detailsVisible = !_detailsVisible);
  }

  Set<String> _collapsibleNodeKeysFor(WorkspaceSearchState state) {
    if (identical(_cachedCollapsibleResult, state.result) &&
        _cachedCollapsibleViewAsTree == state.viewAsTree) {
      return _cachedCollapsibleNodeKeys;
    }
    _cachedCollapsibleResult = state.result;
    _cachedCollapsibleViewAsTree = state.viewAsTree;
    _cachedCollapsibleNodeKeys = workspaceSearchCollapsibleNodeKeys(
      state.result,
      viewAsTree: state.viewAsTree,
    );
    return _cachedCollapsibleNodeKeys;
  }

  _SearchRows _rowsFor(WorkspaceSearchState state) {
    if (identical(_cachedRowsResult, state.result) &&
        identical(
          _cachedRowsCollapsedNodeKeys,
          state.collapsedResultNodeKeys,
        ) &&
        _cachedRowsViewAsTree == state.viewAsTree) {
      return _cachedRows;
    }
    _cachedRowsResult = state.result;
    _cachedRowsCollapsedNodeKeys = state.collapsedResultNodeKeys;
    _cachedRowsViewAsTree = state.viewAsTree;
    _cachedRows = _SearchRows.from(
      state.result,
      collapsedResultNodeKeys: state.collapsedResultNodeKeys,
      viewAsTree: state.viewAsTree,
    );
    return _cachedRows;
  }
}
