import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Finds a tooltip by [message], like `find.byTooltip`.
///
/// `find.byTooltip` reads the message of a `Tooltip` that sets
/// `excludeFromSemantics` only when it is the `package:flutter/material.dart`
/// widget. This finder applies the same rule to the `material_ui` [Tooltip].
Finder findTooltip(Pattern message, {bool skipOffstage = true}) {
  bool matches(String text) =>
      message is RegExp ? message.hasMatch(text) : text == message;
  return find.byWidgetPredicate((widget) {
    if (widget is Tooltip) {
      final text = widget.message ?? widget.richMessage!.toPlainText();
      if ((widget.excludeFromSemantics ?? false) || text.isEmpty) {
        return matches(text);
      }
    }
    return widget is RawTooltip && matches(widget.semanticsTooltip ?? '');
  }, skipOffstage: skipOffstage);
}
