import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_details_toggle_signal.dart';
import 'package:alera/src/features/app_menu/presentation/app_menu_actions.dart';
import 'package:alera/src/features/activity/application/activity_navigation.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_close_confirmation.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_composer_commands.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_find_requests.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_shortcut_targets.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_title_actions.dart';
import 'package:alera/src/features/agent_chat/domain/agent_chat_tab.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_launch_scope.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart'
    show AgentChatRef, AgentChatUpdateRequired;
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_command_palette_dialog.dart';
import 'package:alera/src/features/workbench/application/workbench_listing.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_search_reveal.dart';
import 'package:alera/src/features/workbench/domain/workspace_panel.dart';
import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/features/workbench/presentation/workbench_dialog_launchers.dart';
import 'package:alera/src/features/workbench/presentation/workbench_hand_off_launchers.dart';
import 'package:alera/src/features/workbench/presentation/workbench_pane_focus_registry.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

part 'keyboard_command_dispatcher_agent_chat.dart';
part 'keyboard_command_dispatcher_navigation.dart';

/// Maps a [KeyboardActionId] to concrete app behavior, reusing existing
/// controller methods and dialog flows. Construct one per dispatch with the
/// current [ref] and a [context] suitable for showing dialogs/toasts.
class const KeyboardCommandDispatcher({
  required final WidgetRef ref,
  required final BuildContext context,
  final TerminalSessionHandle? terminalSession,

  /// The instance of the scoped surface that held the focus, such as the
  /// chat id for a binding scoped to an agent chat.
  final String? scopeTarget,
}) {
  /// Restore the active workbench pane after a global surface was dismissed.
  void focusActivePane() => _focusActivePane();

  /// Runs [id]. Returns `false` only when a chat action found no focused
  /// chat that could use it, so the caller can let the key through.
  bool dispatch(KeyboardActionId id) {
    if (ref.read(activityNavigationProvider).visible &&
        keybindingDefinitions.firstWhere((action) => action.id == id).group !=
            KeyboardActionGroup.global) {
      return _agentChatShortcutFor(id) == null;
    }
    switch (id) {
      case KeyboardActionId.openActivity:
        openActivityFromAppMenu(ref);
      case KeyboardActionId.openSettings:
        unawaited(openSettingsDialog(context));
      case KeyboardActionId.newAutomation:
        startNewAutomation(ref);
      case KeyboardActionId.openQuickOpen:
        unawaited(showQuickOpenFlow(context, ref));
      case KeyboardActionId.openCommandPalette:
        unawaited(
          showKeyboardCommandPalette(
            context,
            onExecute: (command) => dispatch(command),
          ),
        );
      case KeyboardActionId.addProject:
        unawaited(showAddProjectFlow(context, ref));
      case KeyboardActionId.toggleSidebar:
        _toggleSidebar();
      case KeyboardActionId.toggleWorkspaceDetails:
        final id = ref.read(workbenchControllerProvider).activeWorkspaceId;
        if (id != null) {
          ref.read(workspaceDetailsToggleSignalProvider(id).notifier).toggle();
        }
      case KeyboardActionId.toggleContextPanel:
        _toggleContextPanel();
      case KeyboardActionId.showExplorer:
        _showContextPanel(.explorer);
      case KeyboardActionId.showSourceControl:
        _showContextPanel(.gitDiff);
      case KeyboardActionId.createWorkspace:
        final project = ref.read(workbenchControllerProvider).activeProject;
        unawaited(
          showCreateWorkspaceFlow(context, ref, initialProject: project),
        );
      case KeyboardActionId.handOffWorkspace:
        unawaited(_handOffActiveWorkspace());
      case KeyboardActionId.handOnWorkspace:
        unawaited(_handOnActiveWorkspace());
      case KeyboardActionId.navigateBack:
        unawaited(ref.read(workbenchControllerProvider.notifier).goBack());
      case KeyboardActionId.navigateForward:
        unawaited(ref.read(workbenchControllerProvider.notifier).goForward());
      case KeyboardActionId.previousWorkspace:
        _cycleWorkspace(-1);
      case KeyboardActionId.nextWorkspace:
        _cycleWorkspace(1);
      case KeyboardActionId.findInFiles:
        _revealWorkspaceSearch(replace: false);
      case KeyboardActionId.findInTerminal:
        _openTerminalSearch();
      case KeyboardActionId.toggleTerminalComposer:
        _toggleTerminalComposer();
      case KeyboardActionId.replaceInFiles:
        _revealWorkspaceSearch(replace: true);
      case KeyboardActionId.saveFile:
        _saveActiveEditor();
      case KeyboardActionId.newTerminalTab:
        _newTerminalTab();
      case KeyboardActionId.newAgentChatTab:
        unawaited(_newAgentChat());
      case KeyboardActionId.chooseAgentChatModel:
        _chooseAgentChatModel();
      case KeyboardActionId.findInAgentChat:
        _findInAgentChat();
      case KeyboardActionId.regenerateAgentChatTitle:
        unawaited(_regenerateAgentChatTitle());
      case KeyboardActionId.increaseAgentChatEffort ||
          KeyboardActionId.decreaseAgentChatEffort ||
          KeyboardActionId.cycleAgentChatMode ||
          KeyboardActionId.stopAgentChatTurn ||
          KeyboardActionId.editLastQueuedMessage ||
          KeyboardActionId.steerNextQueuedMessage:
        return _runAgentChatShortcut(id);
      case KeyboardActionId.closeTab:
        _closeActiveTab();
      case KeyboardActionId.nextTab:
        _cycleTab(1);
      case KeyboardActionId.previousTab:
        _cycleTab(-1);
      case KeyboardActionId.goToTab1:
      case KeyboardActionId.goToTab2:
      case KeyboardActionId.goToTab3:
      case KeyboardActionId.goToTab4:
      case KeyboardActionId.goToTab5:
      case KeyboardActionId.goToTab6:
      case KeyboardActionId.goToTab7:
      case KeyboardActionId.goToTab8:
        _goToTabIndex(id.tabIndex! - 1);
      case KeyboardActionId.goToTab9:
        _goToLastTab();
      case KeyboardActionId.splitRight:
        _split(.right);
      case KeyboardActionId.splitDown:
        _split(.down);
      case KeyboardActionId.closeSplit:
        _closeSplit();
      case KeyboardActionId.focusNextPane:
        _focusPane(1);
      case KeyboardActionId.focusPreviousPane:
        _focusPane(-1);
    }
    return true;
  }

  Future<void> _handOffActiveWorkspace() async {
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    if (workspace == null || !workspace.isMain) {
      return;
    }
    await showHandOffWorkspaceFlow(context, ref, workspace: workspace);
  }

  Future<void> _handOnActiveWorkspace() async {
    final state = ref.read(workbenchControllerProvider);
    final workspace = state.activeWorkspace;
    final project = state.activeProject;
    if (workspace == null || project == null || workspace.isMain) {
      return;
    }
    await showHandOnWorkspaceFlow(
      context,
      ref,
      project: project,
      workspace: workspace,
    );
  }

  void _toggleSidebar() {
    final controller = ref.read(workbenchControllerProvider.notifier);
    final collapsed = ref.read(workbenchControllerProvider).collapsed;
    controller.setCollapsed(!collapsed);
    if (!collapsed) {
      // Collapsing the sidebar that held the focus (its search field, a row
      // menu) must not park the keyboard on the shortcut layer.
      _focusActivePane();
    }
  }

  void _newTerminalTab() {
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    if (workspace == null) {
      return;
    }
    final controller = ref.read(workbenchControllerProvider.notifier);
    final runtime = ref.read(terminalRuntimeProvider);
    unawaited(() async {
      final tab = await controller.createTerminalTab(workspace);
      runtime.sessionFor(workspace: workspace, tab: tab).requestFocus();
    }());
  }

  Future<void> _newAgentChat() async {
    final state = ref.read(workbenchControllerProvider);
    final workspace = state.activeWorkspace;
    if (workspace == null) return;
    if (!await ref.read(agentChatSupportedProvider.future)) {
      AleraToast.publish(message: const AgentChatUpdateRequired().toString());
      return;
    }
    if (!context.mounted) return;
    final groupId = state.layoutFor(workspace.id)?.activeGroupId;
    await launchNewAgentChat(
      context,
      ref,
      workspace: workspace,
      targetGroupId: groupId == null || groupId.isEmpty ? null : groupId,
    );
  }

  void _showContextPanel(WorkbenchContextPanelTab tab) {
    final state = ref.read(workbenchControllerProvider);
    if (state.activeWorkspace == null) {
      return;
    }
    final controller = ref.read(workbenchControllerProvider.notifier);
    controller.setContextPanelTab(tab);
    controller.setRightSidebarVisible(true);
  }

  void _openTerminalSearch() {
    final directSession = terminalSession;
    if (directSession != null) {
      directSession.openSearch();
      return;
    }
    final state = ref.read(workbenchControllerProvider);
    final tab = state.activeWorkspaceTab;
    if (tab == null || tab.kind != WorkspaceTabKind.terminal) {
      return;
    }
    ref.read(terminalRuntimeProvider).peekSession(tab.id)?.openSearch();
  }

  void _toggleTerminalComposer() {
    final directSession = terminalSession;
    if (directSession != null) {
      directSession.composerController.toggle();
      return;
    }
    final tab = ref.read(workbenchControllerProvider).activeWorkspaceTab;
    if (tab == null || tab.kind != WorkspaceTabKind.terminal) {
      return;
    }
    ref
        .read(terminalRuntimeProvider)
        .peekSession(tab.id)
        ?.composerController
        .toggle();
  }

  void _saveActiveEditor() {
    final tab = ref.read(workbenchControllerProvider).activeWorkspaceTab;
    if (tab == null || tab.kind != WorkspaceTabKind.editor) {
      return;
    }
    unawaited(ref.read(editorSessionRegistryProvider).save(tab.id));
  }

  void _closeActiveTab() {
    final state = ref.read(workbenchControllerProvider);
    final workspace = state.activeWorkspace;
    if (workspace != null) {
      final tool = WorkspaceTool.forKey(
        state.workspacePanelFor(workspace.id).focusedKey,
      );
      if (tool != null) {
        ref
            .read(workbenchControllerProvider.notifier)
            .closeWorkspaceTool(workspace.id, tool);
        return;
      }
    }
    if (workspace == null) {
      return;
    }
    final focusedTabId = WorkspacePanel.tabId(
      state.workspacePanelFor(workspace.id).focusedKey,
    );
    final tab = focusedTabId == null
        ? state.activeWorkspaceTab
        : state
                  .tabsFor(workspace.id)
                  .where((candidate) => candidate.id == focusedTabId)
                  .firstOrNull ??
              state.activeWorkspaceTab;
    if (tab == null) {
      return;
    }
    unawaited(() async {
      final registry = ref.read(editorSessionRegistryProvider);
      if (registry.isDirty(tab.id)) {
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AleraConfirmDialog(
            title: 'Close unsaved editor?',
            message: '${tab.title} has unsaved changes.',
            confirmLabel: 'Close',
            destructive: true,
          ),
        );
        if (confirmed != true) {
          return;
        }
      }
      if (!context.mounted) return;
      if (!await confirmCloseAgentChatTabs(context, ref, <WorkspaceTabRecord>[
        tab,
      ])) {
        return;
      }
      if (!context.mounted) return;
      // The controller disposes the terminal handle and editor document.
      await ref
          .read(workbenchControllerProvider.notifier)
          .closeWorkspaceTab(workspace: workspace, tabId: tab.id);
    }());
  }

  void _cycleTab(int delta) {
    final keys = _focusedPaneTabKeys;
    if (keys.length < 2) {
      return;
    }
    final currentKey = _focusedPaneKey;
    final index = keys.indexOf(currentKey ?? '');
    final base = index < 0 ? 0 : index;
    _goToTabIndex(_wrapIndex(base + delta, keys.length));
  }

  void _goToTabIndex(int index) {
    final state = ref.read(workbenchControllerProvider);
    final workspaceId = state.activeWorkspaceId;
    if (workspaceId == null) {
      return;
    }
    final keys = _focusedPaneTabKeys;
    if (index >= 0 && index < keys.length) {
      ref
          .read(workbenchControllerProvider.notifier)
          .selectWorkspacePanelKey(workspaceId, keys[index]);
    }
  }

  void _goToLastTab() {
    final keys = _focusedPaneTabKeys;
    if (keys.isEmpty) {
      return;
    }
    _goToTabIndex(keys.length - 1);
  }

  void _split(WorkbenchDropZone zone) {
    final state = ref.read(workbenchControllerProvider);
    final workspace = state.activeWorkspace;
    if (workspace == null) {
      return;
    }
    final controller = ref.read(workbenchControllerProvider.notifier);
    final runtime = ref.read(terminalRuntimeProvider);
    final panel = state.workspacePanelFor(workspace.id);
    final tree =
        panel.treeForKey(panel.focusedKey ?? '') ?? WorkspacePanelTree.right;
    final layout = tree == WorkspacePanelTree.main
        ? panel.ensuredMainLayout(workspace.id)
        : panel.ensuredLayout(workspace.id);
    final groupId = layout.activeGroupId;
    unawaited(() async {
      final tab = await controller.splitWorkbenchGroupWithTerminal(
        workspace: workspace,
        groupId: groupId,
        zone: zone,
      );
      runtime.sessionFor(workspace: workspace, tab: tab).requestFocus();
    }());
  }

  void _closeSplit() {
    final state = ref.read(workbenchControllerProvider);
    final workspace = state.activeWorkspace;
    if (workspace == null) {
      return;
    }
    final panel = state.workspacePanelFor(workspace.id);
    final tree =
        panel.treeForKey(panel.focusedKey ?? '') ?? WorkspacePanelTree.right;
    final layout = tree == WorkspacePanelTree.main
        ? panel.ensuredMainLayout(workspace.id)
        : panel.ensuredLayout(workspace.id);
    if (layout.groups.length < 2) {
      return;
    }
    unawaited(
      ref
          .read(workbenchControllerProvider.notifier)
          .mergeWorkbenchGroupIntoSibling(
            workspaceId: workspace.id,
            groupId: layout.activeGroupId,
          ),
    );
  }

  List<String> get _workspacePanelNavigationKeys {
    final state = ref.read(workbenchControllerProvider);
    final id = state.activeWorkspaceId;
    if (id == null) return const <String>[];
    final panel = state.workspacePanelFor(id);
    return <String>[
      ...panel.mainKeys,
      for (final key in panel.tabKeys)
        if (!panel.mainKeys.contains(key)) key,
    ];
  }

  /// Active tab of each visible pane, main column then right sidebar, so
  /// Focus Next/Previous Pane moves between columns rather than tabs.
  List<String> get _workspacePanelPaneKeys {
    final state = ref.read(workbenchControllerProvider);
    final id = state.activeWorkspaceId;
    if (id == null) {
      return const <String>[];
    }
    final panel = state.workspacePanelFor(id);
    final seen = <String>{};
    final keys = <String>[];
    void addFrom(WorkbenchLayout layout) {
      for (final groupId in layout.paneGroupIds) {
        final key = layout.groups[groupId]?.activeTabId;
        if (key == null || !seen.add(key)) {
          continue;
        }
        keys.add(key);
      }
    }

    addFrom(panel.ensuredMainLayout(id));
    addFrom(panel.ensuredLayout(id));
    return keys;
  }

  String? get _focusedPaneKey {
    final state = ref.read(workbenchControllerProvider);
    final workspaceId = state.activeWorkspaceId;
    if (workspaceId == null) {
      return null;
    }
    final panel = state.workspacePanelFor(workspaceId);
    return panel.focusedKey ??
        (state.activeWorkspaceTab == null
            ? null
            : WorkspacePanel.tabKey(state.activeWorkspaceTab!.id));
  }

  List<String> get _focusedPaneTabKeys {
    final state = ref.read(workbenchControllerProvider);
    final workspaceId = state.activeWorkspaceId;
    if (workspaceId == null) {
      return const <String>[];
    }
    final panel = state.workspacePanelFor(workspaceId);
    final key = _focusedPaneKey;
    if (key != null) {
      final main = panel.ensuredMainLayout(workspaceId);
      final mainGroupId = main.groupIdForTab(key);
      if (mainGroupId != null) {
        return main.groups[mainGroupId]?.tabIds ?? const <String>[];
      }
      final right = panel.ensuredLayout(workspaceId);
      final rightGroupId = right.groupIdForTab(key);
      if (rightGroupId != null) {
        return right.groups[rightGroupId]?.tabIds ?? const <String>[];
      }
    }
    return panel.ensuredMainLayout(workspaceId).activeGroup?.tabIds ??
        panel.ensuredLayout(workspaceId).activeGroup?.tabIds ??
        const <String>[];
  }
}
