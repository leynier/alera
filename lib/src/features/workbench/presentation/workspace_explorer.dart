import 'package:alera/src/features/error_reporting/presentation/action_failure_toast.dart';

import 'dart:async';

import 'package:alera/src/features/error_reporting/application/user_facing_error_message.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_reveal.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_session_store.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workspace_folder_opener.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/workbench_scrollable_actions.dart';
import 'package:alera/src/features/workspace_agent_comments/presentation/workspace_agent_comment_bar.dart';
import 'package:alera/src/features/workspace_agent_comments/presentation/workspace_agent_comment_composer.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:alera/src/shared/infra/git/git_backend.dart';
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_directory_tree/flutter_directory_tree.dart' as tree;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera/src/design_system/compat/legacy_material_scope.dart';

part 'workspace_explorer_actions.dart';
part 'workspace_explorer_refresh.dart';
part 'workspace_explorer_refresh_queue.dart';
part 'workspace_explorer_widgets.dart';
part 'workspace_explorer_tree.dart';

bool _isDirectoryEntry(native.WorkspaceFileEntry? entry) =>
    entry?.kind.name == 'directory';

class const WorkspaceExplorer({
  super.key,
  required final Workspace workspace,
  required final WorkspaceExplorerMode mode,
  required final ValueChanged<WorkspaceExplorerMode> onModeChanged,
  required final ValueChanged<String> onOpenFile,
  final ValueChanged<String>? onOpenFilePermanently,
  required final Future<void> Function(
    String oldRelativePath,
    String newRelativePath,
  )
  onPathMoved,
  final String? focusedSourceControlRoot,
  final Future<bool> Function(String relativePath)? onFocusSourceControlFolder,
  final VoidCallback? onClearSourceControlRoot,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceExplorer> createState() => _WorkspaceExplorerState();
}

class _WorkspaceExplorerState extends ConsumerState<WorkspaceExplorer> {
  static const String _rootId = 'workspace-root';
  static const String _placeholderPrefix = '__alera_placeholder__:';

  late tree.DirectoryTreeController _controller;
  late final ScrollController _scrollController;
  bool _sessionReady = false;
  final Map<String, List<native.WorkspaceFileEntry>> _childrenByDirectory =
      <String, List<native.WorkspaceFileEntry>>{};
  final Map<String, native.WorkspaceFileEntry> _entryByPath =
      <String, native.WorkspaceFileEntry>{};
  final Map<String, native.WorkspaceFileEntry> _entryByNodeId =
      <String, native.WorkspaceFileEntry>{};
  native.WorkspaceExplorerTreeProjection? _projection;
  native.WorkspaceExplorerWatcherHandle? _watcherHandle;
  StreamSubscription<native.WorkspaceExplorerWatchBatch>? _watchSubscription;
  int _explorerGeneration = 0;
  int _projectionRequestId = 0;
  final Map<String, _PendingExplorerDirectoryReplacement>
  _pendingDirectoryReplacements =
      <String, _PendingExplorerDirectoryReplacement>{};
  bool _directoryReplacementRunning = false;
  _PendingExplorerWatcherUpdate? _pendingWatcherUpdate;
  bool _watcherUpdateRunning = false;
  int _watcherUpdateRequestId = 0;
  Set<String>? _pendingWatchedRefreshPaths;
  bool _watchedRefreshRunning = false;
  late final WorkspaceFileService _workspaceFiles;
  late final EditorSessionRegistry _editorSessions;
  late final WorkspaceFolderOpener _folderOpener;
  late final GitBackend _gitBackend;
  late final WorkspaceExplorerSessionStore _sessionStore;
  GitExplorerStatusSnapshot _gitStatusSnapshot = const .empty();
  _ExplorerClipboard? _clipboard;
  bool _loading = true;
  bool _suppressNextBackgroundMenu = false;
  String? _lastOpenedFilePath;
  DateTime? _lastOpenedFileAt;

  @override
  void initState() {
    super.initState();
    _workspaceFiles = ref.read(workspaceFileServiceProvider);
    _editorSessions = ref.read(editorSessionRegistryProvider);
    _folderOpener = ref.read(workspaceFolderOpenerProvider);
    _gitBackend = ref.read(gitBackendProvider);
    _sessionStore = ref.read(workspaceExplorerSessionStoreProvider);
    _scrollController = ScrollController();
    _controller = tree.DirectoryTreeController(
      data: _buildTreeData(),
      flattenStrategy: const _AleraFlattenStrategy(),
    );
    unawaited(_bootstrapExplorer(generation: _explorerGeneration));
  }

  @override
  void didUpdateWidget(covariant WorkspaceExplorer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspace.id != widget.workspace.id ||
        oldWidget.workspace.path != widget.workspace.path ||
        oldWidget.workspace.hostId != widget.workspace.hostId) {
      final generation = ++_explorerGeneration;
      _pendingWatchedRefreshPaths = null;
      _captureSession(oldWidget.workspace.id);
      _loading = true;
      _sessionReady = false;
      _clipboard = null;
      _resetExplorerProjection();
      _controller.dispose();
      _controller = tree.DirectoryTreeController(
        data: _buildTreeData(),
        flattenStrategy: const _AleraFlattenStrategy(),
      );
      if (_scrollController.hasClients) {
        _scrollController.jumpTo(0);
      }
      unawaited(_restartExplorer(generation: generation));
    } else if (oldWidget.mode != widget.mode) {
      final generation = ++_explorerGeneration;
      _pendingWatchedRefreshPaths = null;
      unawaited(_reloadForModeChange(generation: generation));
    }
  }

  @override
  void deactivate() {
    _captureSession(widget.workspace.id);
    super.deactivate();
  }

  @override
  void dispose() {
    _explorerGeneration += 1;
    _pendingWatchedRefreshPaths = null;
    unawaited(_stopNativeWatcher());
    _scrollController.dispose();
    _controller.dispose();
    super.dispose();
  }

  void _setLoading(bool loading) {
    if (mounted) {
      setState(() => _loading = loading);
    }
  }

  Future<void> _loadDirectory(String relativePath, {int? generation}) async {
    final operationGeneration = generation ?? _explorerGeneration;
    if (!_isCurrentExplorerGeneration(operationGeneration)) {
      return;
    }
    final workspace = widget.workspace;
    final rawChildren = await _workspaceFiles.listWorkspaceChildren(
      workspace: workspace,
      relativePath: relativePath,
      hideIgnored: widget.mode == WorkspaceExplorerMode.hideIgnored,
    );
    final children = _workspaceFiles.applyGitStatusSnapshot(
      rawChildren,
      _gitStatusSnapshot,
    );
    if (!_isCurrentExplorerGeneration(operationGeneration)) {
      return;
    }
    await _replaceDirectoryChildren(
      relativePath,
      children,
      generation: operationGeneration,
    );
  }

  Future<void> _refreshGitStatusSnapshot({int? generation}) async {
    final operationGeneration = generation ?? _explorerGeneration;
    if (!_isCurrentExplorerGeneration(operationGeneration)) {
      return;
    }
    final workspacePath = widget.workspace.path;
    try {
      final snapshot = await _gitBackend.explorerStatusSnapshot(workspacePath);
      if (!_isCurrentExplorerGeneration(operationGeneration)) {
        return;
      }
      _gitStatusSnapshot = snapshot;
    } catch (_) {
      if (_isCurrentExplorerGeneration(operationGeneration)) {
        _gitStatusSnapshot = const GitExplorerStatusSnapshot.empty();
      }
    }
  }

  void _rebuildTree({bool tryPreserveState = true}) {
    if (!mounted) {
      return;
    }
    final next = _buildTreeData();
    _controller.rebuild(next, tryPreserveState: tryPreserveState);
  }

  int _compareDirectoryDepth(String left, String right) {
    final depthComparison = _directoryDepth(left)
        .compareTo(_directoryDepth(right));
    if (depthComparison != 0) {
      return depthComparison;
    }
    return left.compareTo(right);
  }

  int _directoryDepth(String relativePath) {
    if (relativePath.isEmpty) {
      return 0;
    }
    return relativePath.split('/').length;
  }

  tree.TreeData _buildTreeData() {
    final projection = _projection;
    final nodes = projection == null
        ? <String, tree.TreeNode>{
            _rootId: tree.TreeNode(
              id: _rootId,
              name: widget.workspace.name,
              type: tree.NodeType.root,
              parentId: '',
              virtualPath: '/',
              sourcePath: widget.workspace.path,
              isExpanded: true,
            ),
          }
        : <String, tree.TreeNode>{
            for (final node in projection.nodes)
              node.id: tree.TreeNode(
                id: node.id,
                name: node.name,
                type: _treeNodeType(node.kind),
                parentId: node.parentId,
                virtualPath: node.virtualPath,
                sourcePath: node.sourcePath,
                entryId: node.entryId,
                childIds: node.childIds,
                isExpanded: node.isExpanded,
                isVirtual: node.isVirtual,
              ),
          };
    return tree.TreeData(
      nodes: Map<String, tree.TreeNode>.unmodifiableOf(nodes),
      rootId: _rootId,
      visibleRootId: _rootId,
      omitContainerRowAtRoot: true,
    );
  }

  Future<void> _handlePrimaryTap(tree.VisibleNode node) async {
    _select(node);
    final entry = _entryByNodeId[node.id];
    if (_isDirectoryEntry(entry)) {
      await _toggleDirectory(node);
      return;
    }
    if (entry != null) {
      final path = entry.relativePath;
      widget.onOpenFile(path);
      final onOpenPermanently = widget.onOpenFilePermanently;
      final now = DateTime.now();
      if (onOpenPermanently != null &&
          _lastOpenedFilePath == path &&
          _lastOpenedFileAt != null &&
          now.difference(_lastOpenedFileAt!) <= kDoubleTapTimeout) {
        onOpenPermanently(path);
        _lastOpenedFilePath = null;
        _lastOpenedFileAt = null;
      } else {
        _lastOpenedFilePath = path;
        _lastOpenedFileAt = now;
      }
    }
  }

  Future<void> _toggleDirectory(tree.VisibleNode node) async {
    final generation = _explorerGeneration;
    final entry = _entryByNodeId[node.id];
    if (!_isDirectoryEntry(entry)) {
      if (!mounted) {
        return;
      }
      _controller.toggle(node.id);
      return;
    }
    final directory = entry!;
    if (!_childrenByDirectory.containsKey(directory.relativePath)) {
      await _loadDirectory(directory.relativePath, generation: generation);
      if (!_isCurrentExplorerGeneration(generation)) {
        return;
      }
      _rebuildTree();
    }
    _controller.toggle(node.id);
  }

  void _select(tree.VisibleNode node) {
    _controller.selection.selectOnly(node.id);
  }

  void _captureSession(String workspaceId) {
    if (!_sessionReady) {
      return;
    }
    final expanded = <String>{
      for (final nodeId in _controller.expansions.expandedIds)
        if (_relativePathForExpandedNode(nodeId) case final String path) path,
    };
    final scrollOffset = _scrollController.hasClients
        ? _scrollController.offset
        : 0.0;
    _sessionStore.save(
      workspaceId,
      WorkspaceExplorerSession(
        expandedRelativePaths: expanded,
        scrollOffset: scrollOffset,
      ),
    );
  }

  String? _relativePathForExpandedNode(String nodeId) {
    if (nodeId == _rootId || nodeId.startsWith(_placeholderPrefix)) {
      return null;
    }
    final entry = _entryByNodeId[nodeId];
    if (entry != null) {
      return _isDirectoryEntry(entry) ? entry.relativePath : null;
    }
    if (nodeId.startsWith('path:')) {
      final relativePath = nodeId.substring(5);
      return relativePath.isEmpty ? null : relativePath;
    }
    return null;
  }

  void _restoreScroll(double offset) {
    if (offset.abs() < 1) {
      return;
    }
    void apply() {
      if (!mounted || !_scrollController.hasClients) {
        return;
      }
      final max = _scrollController.position.maxScrollExtent;
      _scrollController.jumpTo(offset.clamp(0, max < 0 ? 0 : max).toDouble());
    }

    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      if (_scrollController.hasClients) {
        apply();
        return;
      }
      WidgetsBinding.instance.addPostFrameCallback((_) => apply());
    });
  }

  void _setClipboard(_ExplorerClipboard? clipboard) {
    if (!mounted) {
      return;
    }
    setState(() => _clipboard = clipboard);
  }

  void _suppressBackgroundMenuOnce() {
    _suppressNextBackgroundMenu = true;
  }

  bool _consumeBackgroundMenuSuppression() {
    if (!_suppressNextBackgroundMenu) {
      return false;
    }
    _suppressNextBackgroundMenu = false;
    return true;
  }

  tree.NodeType _treeNodeType(native.WorkspaceExplorerTreeNodeKind kind) {
    return switch (kind) {
      native.WorkspaceExplorerTreeNodeKind.root => tree.NodeType.root,
      native.WorkspaceExplorerTreeNodeKind.folder => tree.NodeType.folder,
      native.WorkspaceExplorerTreeNodeKind.file => tree.NodeType.file,
    };
  }

  @override
  Widget build(BuildContext context) {
    _listenForRevealRequest();
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        _ExplorerToolbar(
          title: widget.workspace.name,
          mode: widget.mode,
          loading: _loading,
          onRefresh: () => unawaited(_reloadRoot()),
          onCollapseAll: _controller.expansions.collapseAll,
          onToggleMode: _toggleMode,
          onSaveAll: () => unawaited(_saveAllEditors()),
          onNewFile: () => unawaited(_createEntry(directory: false)),
          onNewFolder: () => unawaited(_createEntry(directory: true)),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        WorkspaceAgentCommentDraftScope(workspaceId: widget.workspace.id),
        Expanded(
          child: _ExplorerBackgroundMenu(
            shouldSuppress: _consumeBackgroundMenuSuppression,
            onAction: _handleBackgroundAction,
            child: _loading && _controller.visibleNodes.isEmpty
                ? const Center(child: CircularProgressIndicator())
                : tree.DirectoryTreeTheme(
                    data: const tree.DirectoryTreeThemeData(
                      rowHeight: AleraTokens.space32,
                      indent: AleraTokens.space16,
                      selectionColor: AleraTokens.surfaceElevated,
                      focusColor: AleraTokens.surfaceElevated,
                      hoverColor: AleraTokens.surface,
                      roundedCorners: false,
                    ),
                    child: LegacyMaterialScope(
                      child: tree.DirectoryTreeView(
                        controller: _controller,
                        scrollController: _scrollController,
                        padding: const .symmetric(vertical: AleraTokens.space4),
                        expanderSize: AleraTokens.space24,
                        expanderGap: 0,
                        expanderBuilder: _buildExpander,
                        contextMenuDelegate: _ExplorerMenuDelegate(
                          fileManagerLabel: _folderOpener.fileManagerLabel,
                          canReveal: !widget.workspace.isRemote,
                          canFocusSourceControlFolders:
                              widget.onFocusSourceControlFolder != null,
                          isFocusedSourceControlRoot: (node) {
                            return _entryByNodeId[node.id]?.relativePath ==
                                widget.focusedSourceControlRoot;
                          },
                          onMenuOpening: _suppressBackgroundMenuOnce,
                          onAction: _handleMenuAction,
                        ),
                        nodeBuilder: _buildNode,
                      ),
                    ),
                  ),
          ),
        ),
      ],
    );
  }
}
