import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/markdown/alera_code_highlight.dart';
import 'package:flutter/material.dart';
import 'package:gpt_markdown/gpt_markdown.dart';

typedef AleraMarkdownImageBuilder = Widget Function(
  BuildContext context,
  String imageUrl,
  double? width,
  double? height,
);

/// Read-only Markdown in the same look as the desktop Markdown viewer.
///
/// Links and images are delegated to the caller, which owns the URI policy.
class const AleraMarkdownView({
  super.key,
  required final String data,
  required final AleraMarkdownImageBuilder imageBuilder,
  required final ValueChanged<String> onLinkTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final bodyStyle =
        Theme.of(context).textTheme.bodyMedium
            ?.copyWith(color: AleraTokens.foreground, height: 1.45) ??
        const TextStyle(color: AleraTokens.foreground, height: 1.45);
    return SelectionArea(
      child: GptMarkdownTheme(
        gptThemeData: GptMarkdownThemeData(
          brightness: .dark,
          linkColor: AleraTokens.info,
          highlightColor: AleraTokens.accentSubtle,
          hrLineColor: AleraTokens.borderSubtle,
        ),
        child: DefaultTextStyle(
          style: bodyStyle,
          child: GptMarkdown(
            data,
            imageBuilder: imageBuilder,
            codeBuilder: _buildCodeBlock,
            onLinkTap: (url, _) => onLinkTap(url),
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
