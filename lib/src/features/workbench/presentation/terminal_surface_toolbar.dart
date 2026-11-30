import 'dart:async';

import 'package:alera/src/features/workbench/presentation/workspace_details_toolbar_scope.dart';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/domain/terminal_toolbar_placement.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client_models.dart';
import 'package:alera/src/features/workbench/presentation/terminal_pulse_dialog.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:material_ui/material_ui.dart';

class const TerminalSurfaceToolbar({
  super.key,
  required final TerminalSessionHandle session,
  required final Size viewportSize,
  required final TerminalToolbarCorner corner,
  required final bool refreshing,
  required final VoidCallback onRefresh,
  final ValueChanged<TerminalToolbarCorner>? onCornerChanged,
}) extends StatefulWidget {
  @override
  State<TerminalSurfaceToolbar> createState() => _TerminalSurfaceToolbarState();
}

class _TerminalSurfaceToolbarState extends State<TerminalSurfaceToolbar> {
  final GlobalKey _toolbarKey = GlobalKey();
  TerminalToolbarCorner? _localCorner;
  Offset? _dragOrigin;
  WorkspaceDetailsToolbarScope? _detailsScope;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final next = WorkspaceDetailsToolbarScope.maybeOf(context);
    if (next?.onAvailabilityChanged != _detailsScope?.onAvailabilityChanged) {
      _detailsScope?.onAvailabilityChanged(false);
      next?.onAvailabilityChanged(true);
    }
    _detailsScope = next;
  }

  @override
  void dispose() {
    _detailsScope?.onAvailabilityChanged(false);
    super.dispose();
  }

  TerminalToolbarCorner get _corner => _localCorner ?? widget.corner;

  @override
  void didUpdateWidget(TerminalSurfaceToolbar oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.corner != widget.corner && _dragOrigin == null) {
      _localCorner = null;
    }
  }

  void _setCorner(TerminalToolbarCorner corner) {
    if (corner == _corner) {
      return;
    }
    setState(() {
      _localCorner = corner;
      _dragOrigin = null;
    });
    widget.onCornerChanged?.call(corner);
  }

  Future<void> _showCornerMenu(Offset globalPosition) async {
    final overlay =
        Overlay.of(context).context.findRenderObject()! as RenderBox;
    final selected = await showMenu<TerminalToolbarCorner>(
      context: context,
      position: .fromRect(
        .fromPoints(globalPosition, globalPosition),
        Offset.zero & overlay.size,
      ),
      items: <PopupMenuEntry<TerminalToolbarCorner>>[
        for (final corner in TerminalToolbarCorner.values)
          AleraDropdownEntry<TerminalToolbarCorner>(
            value: corner,
            label: corner.label,
            selected: corner == _corner,
          ),
      ],
    );
    if (!mounted || selected == null) {
      return;
    }
    _setCorner(selected);
  }

  void _onPanStart(DragStartDetails details) {
    final toolbarSize = _toolbarKey.currentContext?.size;
    if (toolbarSize == null) {
      return;
    }
    final origin = terminalToolbarOffset(
      corner: _corner,
      viewportWidth: widget.viewportSize.width,
      viewportHeight: widget.viewportSize.height,
      toolbarWidth: toolbarSize.width,
      toolbarHeight: toolbarSize.height,
    );
    setState(() => _dragOrigin = Offset(origin.left, origin.top));
  }

  void _onPanUpdate(DragUpdateDetails details) {
    final origin = _dragOrigin;
    final toolbarSize = _toolbarKey.currentContext?.size;
    if (origin == null || toolbarSize == null) {
      return;
    }
    setState(() {
      _dragOrigin = Offset(
        clampTerminalToolbarLeft(
          left: origin.dx + details.delta.dx,
          viewportWidth: widget.viewportSize.width,
          toolbarWidth: toolbarSize.width,
        ),
        clampTerminalToolbarTop(
          top: origin.dy + details.delta.dy,
          viewportHeight: widget.viewportSize.height,
          toolbarHeight: toolbarSize.height,
        ),
      );
    });
  }

  void _onPanEnd(DragEndDetails details) {
    final origin = _dragOrigin;
    final toolbarSize = _toolbarKey.currentContext?.size;
    if (origin == null || toolbarSize == null) {
      return;
    }
    final next = nearestTerminalToolbarCorner(
      centerX: origin.dx + toolbarSize.width / 2,
      centerY: origin.dy + toolbarSize.height / 2,
      viewportWidth: widget.viewportSize.width,
      viewportHeight: widget.viewportSize.height,
    );
    _setCorner(next);
  }

  @override
  Widget build(BuildContext context) {
    final dragOrigin = _dragOrigin;
    if (dragOrigin != null) {
      return Positioned(
        left: dragOrigin.dx,
        top: dragOrigin.dy,
        child: _buildCluster(),
      );
    }
    final anchor = TerminalToolbarAnchor.forCorner(_corner);
    return Positioned(
      top: anchor.top,
      left: anchor.left,
      right: anchor.right,
      bottom: anchor.bottom,
      child: _buildCluster(),
    );
  }

  Widget _buildCluster() {
    final handle = _MoveToolbarHandle(
      onPanStart: _onPanStart,
      onPanUpdate: _onPanUpdate,
      onPanEnd: _onPanEnd,
    );
    final actions = <Widget>[
      if (widget.session.supportsTerminalPulse) _buildTerminalPulseControl(),
      AleraIconButton(
        tooltip: widget.session.composerController.visible
            ? 'Hide Terminal Composer'
            : 'Show Terminal Composer',
        icon: AleraIcons.composer,
        iconColor: widget.session.composerController.visible
            ? AleraTokens.foreground
            : AleraTokens.foregroundMuted,
        backgroundColor: widget.session.composerController.visible
            ? AleraTokens.accentSubtle
            : AleraTokens.surfaceElevated,
        borderColor: AleraTokens.borderSubtle,
        onPressed: widget.session.composerController.toggle,
      ),
      if (_detailsScope != null)
        FocusScope(
          child: Builder(
            builder: (context) => AleraIconButton(
              tooltip: 'Toggle Workspace Details',
              icon: AleraIcons.review,
              backgroundColor: AleraTokens.surfaceElevated,
              borderColor: AleraTokens.borderSubtle,
              onPressed: () => _detailsScope!.onToggle(context),
            ),
          ),
        ),
      ValueListenableBuilder<TerminalRestoreProgress?>(
        valueListenable: widget.session.restoreProgress,
        builder: (context, progress, _) => AleraIconButton(
          tooltip: widget.refreshing
              ? 'Refreshing Terminal'
              : 'Refresh Terminal',
          icon: widget.refreshing ? AleraIcons.loading : AleraIcons.refresh,
          backgroundColor: AleraTokens.surfaceElevated,
          borderColor: AleraTokens.borderSubtle,
          onPressed:
              widget.refreshing ||
                  widget.session.isResumingOutput ||
                  progress != null
              ? null
              : widget.onRefresh,
        ),
      ),
    ];
    return GestureDetector(
      onSecondaryTapDown: (details) {
        unawaited(_showCornerMenu(details.globalPosition));
      },
      child: Row(
        key: _toolbarKey,
        mainAxisSize: .min,
        spacing: AleraTokens.space2,
        children: <Widget>[
          if (_corner.isRight) handle,
          ...actions,
          if (_corner.isLeft) handle,
        ],
      ),
    );
  }

  Widget _buildTerminalPulseControl() {
    return ValueListenableBuilder<TerminalPulseState>(
      valueListenable: widget.session.terminalPulseState,
      builder: (context, state, _) {
        return AleraIconButton(
          tooltip: !state.statusKnown
              ? 'Configure Terminal Pulse - Status Unavailable'
              : state.armed
              ? 'Configure Terminal Pulse - Armed'
              : 'Configure Terminal Pulse',
          icon: AleraIcons.pulse,
          iconColor: state.statusKnown && state.armed
              ? AleraTokens.foreground
              : AleraTokens.foregroundMuted,
          backgroundColor: state.statusKnown && state.armed
              ? AleraTokens.accentSubtle
              : AleraTokens.surfaceElevated,
          borderColor: AleraTokens.borderSubtle,
          onPressed: () =>
              unawaited(showTerminalPulseDialog(context, widget.session)),
        );
      },
    );
  }
}

class const _MoveToolbarHandle({
  required final GestureDragStartCallback onPanStart,
  required final GestureDragUpdateCallback onPanUpdate,
  required final GestureDragEndCallback onPanEnd,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.move,
      child: GestureDetector(
        onPanStart: onPanStart,
        onPanUpdate: onPanUpdate,
        onPanEnd: onPanEnd,
        child: AleraIconButton(
          tooltip: 'Move Toolbar',
          icon: AleraIcons.dragHandle,
          backgroundColor: AleraTokens.surfaceElevated,
          borderColor: AleraTokens.borderSubtle,
          onPressed: () {},
        ),
      ),
    );
  }
}
