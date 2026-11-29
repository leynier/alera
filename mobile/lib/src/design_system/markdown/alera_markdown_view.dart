import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/markdown/alera_code_highlight.dart';
import 'package:material_ui/material_ui.dart';
import 'package:gpt_markdown/gpt_markdown.dart';
import 'package:alera_mobile/src/design_system/compat/legacy_material_scope.dart';

typedef AleraMarkdownImageBuilder = Widget Function(
  BuildContext context,
  String imageUrl,
  double? width,
  double? height,
);

/// The label of the selection menu item that quotes selected text.
const String aleraMarkdownQuoteLabel = 'Quote';

/// Read-only Markdown in the same look as the desktop Markdown viewer.
///
/// Links and images are delegated to the caller, which owns the URI policy.
/// With [onQuote], the menu of selected text also offers Quote, which hands
/// the selection's plain text to the caller.
class const AleraMarkdownView({
  super.key,
  required final String data,
  required final AleraMarkdownImageBuilder imageBuilder,
  required final ValueChanged<String> onLinkTap,
  final ValueChanged<String>? onQuote,
}) extends StatefulWidget {
  @override
  State<AleraMarkdownView> createState() => _AleraMarkdownViewState();
}

class _AleraMarkdownViewState extends State<AleraMarkdownView> {
  String _selected = '';

  @override
  Widget build(BuildContext context) {
    final bodyStyle =
        Theme.of(context).textTheme.bodyMedium
            ?.copyWith(color: AleraTokens.foreground, height: 1.45) ??
        const TextStyle(color: AleraTokens.foreground, height: 1.45);
    final onQuote = widget.onQuote;
    return SelectionArea(
      onSelectionChanged: onQuote == null
          ? null
          : (content) => _selected = content?.plainText ?? '',
      contextMenuBuilder: (context, state) {
        final items = <ContextMenuButtonItem>[...state.contextMenuButtonItems];
        final selected = _selected;
        if (onQuote != null && selected.trim().isNotEmpty) {
          items.insert(
            0,
            ContextMenuButtonItem(
              label: aleraMarkdownQuoteLabel,
              onPressed: () {
                state.hideToolbar();
                state.clearSelection();
                onQuote(selected);
              },
            ),
          );
        }
        return AdaptiveTextSelectionToolbar.buttonItems(
          anchors: state.contextMenuAnchors,
          buttonItems: items,
        );
      },
      child: GptMarkdownTheme(
        gptThemeData: GptMarkdownThemeData(
          brightness: .dark,
          linkColor: AleraTokens.info,
          highlightColor: AleraTokens.accentSubtle,
          hrLineColor: AleraTokens.borderSubtle,
        ),
        child: DefaultTextStyle(
          style: bodyStyle,
          child: LegacyMaterialScope(
            child: GptMarkdown(
              widget.data,
              imageBuilder: widget.imageBuilder,
              codeBuilder: _buildCodeBlock,
              onLinkTap: (url, _) => widget.onLinkTap(url),
            ),
          ),
        ),
      ),
    );
  }
}

// Code scrolls sideways instead of wrapping: on a phone-width column a wrapped
// line is indistinguishable from two lines. A finished fence in a known
// language is colored like on desktop.
Widget _buildCodeBlock(
  BuildContext context,
  String language,
  String code,
  bool closed,
) {
  final theme = Theme.of(context);
  final name = language.trim();
  // A finished `math` fence is a formula: typeset it like `\[…\]`.
  if (closed && name.toLowerCase() == 'math' && code.trim().isNotEmpty) {
    return SingleChildScrollView(
      scrollDirection: .horizontal,
      child: GptMarkdown('\\[${code.trim()}\\]'),
    );
  }
  final highlighted = closed ? aleraHighlightCode(code, name) : null;
  final mono = AleraTokens.monoStyle.copyWith(color: AleraTokens.foreground);
  return DecoratedBox(
    decoration: BoxDecoration(
      color: AleraTokens.bg,
      border: Border.all(color: AleraTokens.borderSubtle),
      borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
    ),
    child: Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        if (name.isNotEmpty) ...<Widget>[
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space6,
            ),
            child: Text(
              name,
              style: theme.textTheme.labelSmall?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
        ],
        SingleChildScrollView(
          scrollDirection: .horizontal,
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: highlighted == null
              ? Text(code, style: mono)
              : Text.rich(highlighted, style: mono),
        ),
      ],
    ),
  );
}
