import 'package:alera/src/design_system/markdown/alera_markdown_settled_split.dart';
import 'package:flutter/widgets.dart';

/// Longer than any text: the view draws one paragraph, the full parse.
const int markdownInOnePart = 1 << 40;

/// Sets the shortest part for the Markdown view in [child], which splits its
/// text right after this builds.
class const MarkdownPartLength({
  super.key,
  required final int length,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    debugAleraMarkdownPartLength = length;
    return child;
  }
}
