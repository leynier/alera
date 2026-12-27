part of 'workspace_git_diff_panel.dart';

/// Names the row or section header a focused button belongs to.
class const _ChangeRowIdentity({
  required final String rowKey,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => child;
}

/// A button of a row or a section header that can hold the keyboard focus.
class const _ChangeRowButton._({
  required final FocusNode node,
  required final String rowKey,
  required final String action,
}) {
  static _ChangeRowButton? of(FocusNode? node) {
    final context = node?.context;
    if (node == null || context == null || !context.mounted) {
      return null;
    }
    final row = context.findAncestorWidgetOfExactType<_ChangeRowIdentity>();
    final action = context
        .findAncestorWidgetOfExactType<AleraIconButton>()
        ?.tooltip;
    return row == null || action == null
        ? null
        : _ChangeRowButton._(node: node, rowKey: row.rowKey, action: action);
  }
}

/// Decides where the keyboard focus goes when the focused button of the
/// changes list leaves or is disabled.
///
/// Flutter falls back to a button that was used before, which can be Discard
/// of another file, so a repeated Enter would act on it. Here the focus moves
/// only to the same button, on the same row or else on the row that takes its
/// place. Without one it rests on the list, where Enter does nothing.
class const _ChangesListFocus({
  required final String workspacePath,
  required final List<_GitChangeSection> sections,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_ChangesListFocus> createState() => _ChangesListFocusState();
}

class _ChangesListFocusState extends State<_ChangesListFocus> {
  static final Map<Type, Action<Intent>> _actions = <Type, Action<Intent>>{
    NextFocusIntent: _RevealThenMoveFocusAction<NextFocusIntent>(
      NextFocusAction(),
    ),
    PreviousFocusIntent: _RevealThenMoveFocusAction<PreviousFocusIntent>(
      PreviousFocusAction(),
    ),
    DirectionalFocusIntent: _RevealThenMoveFocusAction<DirectionalFocusIntent>(
      DirectionalFocusAction(),
    ),
  };

  final FocusNode _resting = FocusNode(
    debugLabel: 'Source Control changes',
    skipTraversal: true,
  );

  /// The button that gets the focus back once Git is no longer busy.
  _ChangeRowButton? _waiting;
  _FocusedRowKeepAliveState? _keptRow;

  @override
  void didUpdateWidget(_ChangesListFocus oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The scope remembers its focused button while a dialog or another pane
    // has the focus, and gives it back later.
    final focused = _resting.enclosingScope?.focusedChild;
    final before = focused == _resting
        ? _waiting
        : _contains(focused)
        ? _ChangeRowButton.of(focused)
        : null;
    if (before == null) {
      _waiting = null;
      return;
    }
    final rowKey = oldWidget.workspacePath == widget.workspacePath
        ? _rowInPlaceOf(before.rowKey, oldWidget.sections)
        : null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _settle(rowKey, before.action);
      }
    });
  }

  @override
  void dispose() {
    _resting.dispose();
    super.dispose();
  }

  /// Whether [node] is inside the list. A field outside it can be leaving the
  /// tree in this same frame, when its context must not be used.
  bool _contains(FocusNode? node) =>
      node?.ancestors.contains(_resting) ?? false;

  String? _rowInPlaceOf(String rowKey, List<_GitChangeSection> before) {
    for (final section in widget.sections) {
      if (section.key == rowKey ||
          section.rows.any((row) => row.key == rowKey)) {
        return rowKey;
      }
    }
    for (final section in before) {
      final index = section.rows.indexWhere((row) => row.key == rowKey);
      if (index < 0) {
        continue;
      }
      final row = section.rows[index];
      final now = widget.sections
          .where((other) => other.key == section.key)
          .firstOrNull;
      // A collapsed folder hides the row, and nothing takes its place.
      if (now == null || now.hasChange(row)) {
        return null;
      }
      final shown = <String>{for (final other in now.rows) other.key};
      final next = section.rows
          .skip(index + 1)
          .where((other) => shown.contains(other.key))
          .firstOrNull;
      // A folder button acts on more files than a file button.
      return next?.runtimeType == row.runtimeType ? next?.key : null;
    }
    return null;
  }

  void _settle(String? rowKey, String action) {
    FocusManager.instance.applyFocusChangesIfNeeded();
    final target = rowKey == null
        ? null
        : _resting.descendants
              .map(_ChangeRowButton.of)
              .nonNulls
              .where((it) => it.rowKey == rowKey && it.action == action)
              .firstOrNull;
    final ready = target != null && target.node.canRequestFocus;
    _waiting = ready ? null : target;
    keepRow(
      target?.node.context
          ?.findAncestorStateOfType<_FocusedRowKeepAliveState>(),
    );
    _focusInScope(ready ? target.node : _resting);
  }

  /// Makes [node] the focus of its scope, without taking the focus from a
  /// dialog or another pane that has it.
  void _focusInScope(FocusNode node) {
    final scope = node.enclosingScope;
    if (scope == null || scope.focusedChild == node) {
      return;
    }
    // Not `primaryFocus`: it is the root while the window is in the background.
    FocusNode current = FocusManager.instance.rootScope;
    while (current is FocusScopeNode && current.focusedChild != null) {
      current = current.focusedChild!;
    }
    node.requestFocus();
    if (current != scope && !current.ancestors.contains(scope)) {
      current.requestFocus();
    }
  }

  /// Keeps [row] mounted while it is scrolled out of view, instead of the row
  /// kept before.
  void keepRow(_FocusedRowKeepAliveState? row) {
    final before = _keptRow;
    if (before == row) {
      return;
    }
    _keptRow = row;
    if (before != null && before.mounted) {
      before.keptRowChanged();
    }
    row?.keptRowChanged();
  }

  @override
  Widget build(BuildContext context) {
    return Actions(
      actions: _actions,
      child: Focus(
        focusNode: _resting,
        includeSemantics: false,
        child: widget.child,
      ),
    );
  }
}

/// Keeps the row that holds the keyboard focus of the list mounted while it is
/// scrolled out of view, so scrolling does not drop the focus.
class const _FocusedRowKeepAlive({super.key, required final Widget child})
    extends StatefulWidget {
  @override
  State<_FocusedRowKeepAlive> createState() => _FocusedRowKeepAliveState();
}

class _FocusedRowKeepAliveState extends State<_FocusedRowKeepAlive>
    with AutomaticKeepAliveClientMixin {
  late final _ChangesListFocusState _list = context
      .findAncestorStateOfType<_ChangesListFocusState>()!;

  @override
  bool get wantKeepAlive => _list._keptRow == this;

  void keptRowChanged() => updateKeepAlive();

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onFocusChange: (focused) {
        if (focused) {
          _list.keepRow(this);
        } else if (wantKeepAlive && !_isFocusOfScope) {
          _list.keepRow(null);
        }
      },
      child: widget.child,
    );
  }

  /// True while a dialog or another pane has the focus and will give it back.
  bool get _isFocusOfScope {
    final focused = _list._resting.enclosingScope?.focusedChild;
    return _list._contains(focused) &&
        focused?.context
                ?.findAncestorStateOfType<_FocusedRowKeepAliveState>() ==
            this;
  }

  @override
  void dispose() {
    if (_list._keptRow == this) {
      _list._keptRow = null;
    }
    super.dispose();
  }

  /// Scrolls to this row when it is mounted but outside the built range, and
  /// says whether it had to.
  bool revealIfParked() {
    RenderObject? row = context.findRenderObject();
    while (row != null && row.parentData is! SliverMultiBoxAdaptorParentData) {
      row = row.parent;
    }
    final parentData = row?.parentData;
    final list = row?.parent;
    if (row is! RenderBox ||
        parentData is! SliverMultiBoxAdaptorParentData ||
        !parentData.keptAlive ||
        list is! RenderSliverMultiBoxAdaptor) {
      return false;
    }
    final position = Scrollable.of(context).position;
    final rowOffset =
        list.constraints.precedingScrollExtent +
        parentData.index! * row.size.height;
    position.jumpTo(
      (rowOffset - position.viewportDimension / 2).clamp(
        position.minScrollExtent,
        position.maxScrollExtent,
      ),
    );
    return true;
  }
}

/// Moves the keyboard focus from the focused row to its neighbor, also when
/// the focused row was scrolled away: a row outside the built range has no
/// position on screen, and its neighbors do not exist until it is back.
class _RevealThenMoveFocusAction<T extends Intent>(final Action<T> _move)
    extends Action<T> {
  @override
  Object? invoke(T intent) {
    final row = primaryFocus?.context
        ?.findAncestorStateOfType<_FocusedRowKeepAliveState>();
    if (row == null || !row.revealIfParked()) {
      return _move.invoke(intent);
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (row.mounted) {
        _move.invoke(intent);
      }
    });
    return true;
  }

  @override
  KeyEventResult toKeyEventResult(T intent, covariant Object? invokeResult) =>
      _move.toKeyEventResult(intent, invokeResult);
}
