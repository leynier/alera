import 'package:flutter/rendering.dart';

/// Passes the paragraphs below it on to [parent], the selection area's
/// registrar, and knows whether one of them holds a selection.
final class AleraMarkdownSelectionWatch(
  final SelectionRegistrar parent,
  final VoidCallback onChanged,
) implements SelectionRegistrar {
  final Set<Selectable> _selectables = <Selectable>{};

  bool get hasSelection => _selectables.any(
    (selectable) => selectable.value.status == SelectionStatus.uncollapsed,
  );

  @override
  void add(Selectable selectable) {
    if (_selectables.add(selectable)) selectable.addListener(onChanged);
    parent.add(selectable);
  }

  @override
  void remove(Selectable selectable) {
    if (_selectables.remove(selectable)) selectable.removeListener(onChanged);
    parent.remove(selectable);
  }
}
