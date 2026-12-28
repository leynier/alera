import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/subject_bound_questions.dart';
import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/application/keyboard_command_dispatcher.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_drop_target.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_workspace_file_opener.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/domain/terminal_toolbar_placement.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/features/workbench/presentation/terminal_search_controller.dart';
import 'package:alera/src/features/workbench/presentation/terminal_search_overlay.dart';
import 'package:alera/src/features/workbench/presentation/workspace_details_toolbar_scope.dart';
import 'package:alera/src/features/workbench/presentation/terminal_surface_toolbar.dart';
import 'package:alera/src/features/workbench/presentation/workbench_pane_focus_registry.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:alera/src/features/automations/presentation/automation_terminal_banner.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

part 'terminal_surface_states.dart';

class const TerminalSurface({
  super.key,
  required final TerminalSessionHandle session,
  final bool autofocus = false,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalSurface> createState() => _TerminalSurfaceState();
}

class _TerminalSurfaceState extends ConsumerState<TerminalSurface>
    with SubjectBoundQuestions<TerminalSurface> {
  TerminalVisibilityLease? _visibilityLease;
  late TerminalRetentionLease _retentionLease;
  bool _refreshing = false;
  int _refreshGeneration = 0;
  late bool _composerVisible;

  @override
  void initState() {
    super.initState();
    _retentionLease = widget.session.acquireRetention();
    _attachComposer(widget.session);
    _scheduleStart(widget.session);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _syncVisibilityLease();
  }

  void _syncVisibilityLease() {
    if (TickerMode.valuesOf(context).enabled) {
      _visibilityLease ??= widget.session.acquireVisibility();
    } else {
      _visibilityLease?.dispose();
      _visibilityLease = null;
    }
  }

  @override
  Object questionSubject(TerminalSurface widget) => widget.session;

  @override
  void didUpdateWidget(TerminalSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.session != widget.session) {
      _refreshGeneration += 1;
      _refreshing = false;
      _visibilityLease?.dispose();
      _visibilityLease = null;
      _detachComposer(oldWidget.session);
      final oldRetention = _retentionLease;
      // Releasing an owner may sweep every handle, including the replacement.
      _retentionLease = widget.session.acquireRetention();
      oldRetention.dispose();
      _syncVisibilityLease();
      _attachComposer(widget.session);
      _scheduleStart(widget.session);
    }
    if (!oldWidget.autofocus && widget.autofocus) {
      _claimFocusIfPaneIdle();
    }
  }

  /// The pane just became the active group without a pointer (Focus Next
  /// Pane on a pane never focused before, a merged split, a dropped tab). Give
  /// the emulator the keyboard only while the focus is parked on a scope, so
  /// a field the user is typing in, or the composer of this pane, keeps it.
  void _claimFocusIfPaneIdle() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && workbenchFocusIsParked()) {
        widget.session.requestFocus();
      }
    });
  }

  @override
  void dispose() {
    _visibilityLease?.dispose();
    _visibilityLease = null;
    _detachComposer(widget.session);
    _retentionLease.dispose();
    super.dispose();
  }

  void _attachComposer(TerminalSessionHandle session) {
    _composerVisible = session.composerController.visible;
    session.composerController.addListener(_handleComposerChanged);
  }

  void _detachComposer(TerminalSessionHandle session) {
    session.composerController.removeListener(_handleComposerChanged);
  }

  void _handleComposerChanged() {
    final visible = widget.session.composerController.visible;
    if (visible == _composerVisible) {
      return;
    }
    _composerVisible = visible;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.session.composerController.visible != visible) {
        return;
      }
      if (visible) {
        widget.session.composerController.focusNode.requestFocus();
      } else {
        widget.session.requestFocus();
      }
    });
  }

  void _scheduleStart(TerminalSessionHandle session) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.session != session) {
        return;
      }
      unawaited(session.ensureStarted());
    });
  }

  Future<void> _refreshTerminal() async {
    if (_refreshing ||
        widget.session.isResumingOutput ||
        widget.session.restoreProgress.value != null) {
      return;
    }
    final generation = ++_refreshGeneration;
    setState(() => _refreshing = true);
    try {
      await widget.session.refreshRendering();
    } finally {
      if (mounted && generation == _refreshGeneration) {
        setState(() => _refreshing = false);
      }
    }
  }

  /// Intercepts Alera shortcuts before the key reaches the PTY. Returning
  /// `handled` swallows the key; `ignored` lets the terminal/shell receive it.
  KeyEventResult _handleTerminalKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = ref.read(settingsControllerProvider).keyboard;
    final resolver = KeybindingResolver(settings: keyboard);
    final modifiers = KeyModifierState.fromKeyboard(.instance);
    final resolved = resolver.resolveAction(event, modifiers);
    if (resolved == null) {
      return KeyEventResult.ignored;
    }
    // Under terminal-first, defer everything except bindings explicitly marked
    // as safe to intercept while a terminal is focused.
    if (keyboard.terminalPolicy == TerminalShortcutPolicy.terminalFirst &&
        !resolved.allowInTerminal) {
      return KeyEventResult.ignored;
    }
    final handled = KeyboardCommandDispatcher(
      ref: ref,
      context: context,
      terminalSession: widget.session,
    ).dispatch(resolved.id);
    return handled ? KeyEventResult.handled : KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    // Keep the surface usable in isolated previews and test harnesses that do
    // not mount the application ProviderScope.
    final hasProviderScope = _hasProviderScope(context);
    final toolbarCorner = hasProviderScope
        ? ref.watch(
            settingsControllerProvider.select(
              (settings) => settings.terminal.toolbarCorner,
            ),
          )
        : TerminalToolbarCorner.topRight;
    return AnimatedBuilder(
      animation: .merge(<Listenable>[
        widget.session,
        widget.session.composerController,
      ]),
      builder: (context, _) => _buildSurface(
        context,
        toolbarCorner: toolbarCorner,
        canPersistToolbarCorner: hasProviderScope,
      ),
    );
  }

  Widget _buildSurface(
    BuildContext context, {
    required TerminalToolbarCorner toolbarCorner,
    required bool canPersistToolbarCorner,
  }) {
    final error = switch (widget.session.errorMessage) {
      final String message when message.trim().isNotEmpty => message,
      _ => null,
    };
    final operation = error == null ? widget.session.operation : null;
    final searchController = widget.session.searchController;
    return DropTarget(
      enable: error == null,
      onDragDone: (details) {
        handleTerminalFileDrop(
          session: widget.session,
          paths: details.files.map((file) => file.path),
          globalPosition: details.globalPosition,
        );
      },
      child: DragTarget<TerminalPathDragPayload>(
        onWillAcceptWithDetails: (_) => error == null,
        onAcceptWithDetails: (details) {
          handleTerminalPathDrop(
            session: widget.session,
            paths: details.data.paths,
          );
        },
        builder: (context, _, _) => _buildSurfaceContent(
          context,
          error: error,
          operation: operation,
          searchController: searchController,
          toolbarCorner: toolbarCorner,
          canPersistToolbarCorner: canPersistToolbarCorner,
        ),
      ),
    );
  }

  Widget _buildSurfaceContent(
    BuildContext context, {
    required String? error,
    required TerminalSessionOperation? operation,
    required TerminalSearchController? searchController,
    required TerminalToolbarCorner toolbarCorner,
    required bool canPersistToolbarCorner,
  }) {
    final observing = widget.session.isObservingAutomation;
    return Column(
      children: <Widget>[
        if (observing)
          AutomationTerminalBanner(
            tabId: widget.session.tabId,
            runId: widget.session.automationRunId,
          ),
        Expanded(
          child: _buildTerminalViewport(
            context,
            error: error,
            operation: operation,
            searchController: searchController,
            toolbarCorner: toolbarCorner,
            canPersistToolbarCorner: canPersistToolbarCorner,
          ),
        ),
        if (widget.session.composerController.visible && !observing)
          buildTerminalComposerForWorkspace(ref, widget.session),
      ],
    );
  }

  Widget _buildTerminalViewport(
    BuildContext context, {
    required String? error,
    required TerminalSessionOperation? operation,
    required TerminalSearchController? searchController,
    required TerminalToolbarCorner toolbarCorner,
    required bool canPersistToolbarCorner,
  }) {
    final toolbarButtonCount = terminalToolbarButtonCount(
      supportsPulse: widget.session.supportsTerminalPulse,
      supportsWorkspaceDetails:
          WorkspaceDetailsToolbarScope.maybeOf(context) != null,
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        return Stack(
          children: <Widget>[
            Positioned.fill(child: _buildTerminalContent(context, error)),
            if (operation != null)
              Positioned.fill(
                child: _TerminalOperationState(operation: operation),
              ),
            if (error == null) _buildRestoreOverlay(),
            TerminalSurfaceToolbar(
              session: widget.session,
              viewportSize: constraints.biggest,
              corner: toolbarCorner,
              refreshing: _refreshing,
              onRefresh: () => unawaited(_refreshTerminal()),
              onCornerChanged: canPersistToolbarCorner
                  ? _persistToolbarCorner
                  : null,
            ),
            if (searchController?.isOpen == true)
              _buildSearchOverlay(
                searchController!,
                toolbarCorner,
                toolbarButtonCount,
              ),
          ],
        );
      },
    );
  }

  Widget _buildTerminalContent(BuildContext context, String? error) {
    if (error != null) {
      return _TerminalErrorState(
        message: error,
        onReconnect: widget.session.reconnect,
        onRestart: widget.session.canRestart
            ? () => _confirmRestart(context)
            : null,
      );
    }
    return DecoratedBox(
      decoration: const BoxDecoration(color: AleraTokens.bg),
      child: widget.session.buildView(
        autofocus: widget.autofocus,
        onKeyEvent: _handleTerminalKey,
      ),
    );
  }

  Widget _buildRestoreOverlay() {
    // Restoring an evicted terminal replays its whole scrollback over several
    // frames, so cover the area until the history is back.
    return Positioned.fill(
      child: ValueListenableBuilder<TerminalRestoreProgress?>(
        valueListenable: widget.session.restoreProgress,
        builder: (context, progress, _) {
          if (progress == null) {
            return const SizedBox.shrink();
          }
          return _TerminalRestoreState(progress: progress);
        },
      ),
    );
  }

  Widget _buildSearchOverlay(
    TerminalSearchController searchController,
    TerminalToolbarCorner toolbarCorner,
    int toolbarButtonCount,
  ) {
    final layout = terminalSearchOverlayLayout(
      toolbarCorner: toolbarCorner,
      toolbarButtonCount: toolbarButtonCount,
    );
    return Positioned(
      top: AleraTokens.space4,
      left: layout.left,
      right: layout.right,
      child: Align(
        alignment: layout.alignLeft ? Alignment.topLeft : Alignment.topRight,
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            maxWidth: AleraTokens.dialogWideWidth,
          ),
          child: TerminalSearchOverlay(
            controller: searchController,
            onClose: _closeSearch,
          ),
        ),
      ),
    );
  }

  void _persistToolbarCorner(TerminalToolbarCorner corner) {
    final terminal = ref.read(settingsControllerProvider).terminal;
    if (terminal.toolbarCorner == corner) {
      return;
    }
    unawaited(
      ref
          .read(settingsControllerProvider.notifier)
          .updateTerminal(
            (terminal) => terminal.copyWith(toolbarCorner: corner),
          ),
    );
  }

  void _closeSearch() {
    widget.session.closeSearch();
    widget.session.requestFocus();
  }

  bool _hasProviderScope(BuildContext context) {
    try {
      ProviderScope.containerOf(context, listen: false);
      return true;
    } on StateError {
      return false;
    }
  }

  Future<void> _confirmRestart(BuildContext context) async {
    final session = widget.session;
    final confirmed = await askAboutSubject(
      () => showDialog<bool>(
        context: context,
        builder: (dialogContext) {
          return AlertDialog(
            title: const Text('Restart Terminal?'),
            content: Text(
              'This will stop everything running in "${session.displayTitle}" and start a new shell. Terminal history will be preserved.',
            ),
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(false),
                child: const Text('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.of(dialogContext).pop(true),
                child: const Text('Restart Terminal'),
              ),
            ],
          );
        },
      ),
    );
    if (confirmed == true) {
      await session.restart();
    }
  }
}
