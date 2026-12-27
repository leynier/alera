part of 'workspace_git_diff_panel.dart';

/// Keeps the row that holds the keyboard focus mounted while it is scrolled
/// out of view, so scrolling does not drop the focus.
class const _FocusedRowKeepAlive({super.key, required final Widget child})
    extends StatefulWidget {
  @override
  State<_FocusedRowKeepAlive> createState() => _FocusedRowKeepAliveState();
}

class _FocusedRowKeepAliveState extends State<_FocusedRowKeepAlive>
    with AutomaticKeepAliveClientMixin {
  bool _focused = false;

  @override
  bool get wantKeepAlive => _focused;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onFocusChange: (focused) {
        _focused = focused;
        updateKeepAlive();
      },
      child: widget.child,
    );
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
class const _ChangeRowFocusTraversal({required final Widget child})
    extends StatelessWidget {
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

  @override
  Widget build(BuildContext context) =>
      Actions(actions: _actions, child: child);
}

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
