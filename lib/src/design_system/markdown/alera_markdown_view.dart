import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/markdown/alera_code_block.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_streaming_body.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_table.dart';
import 'package:material_ui/material_ui.dart';
import 'package:gpt_markdown/gpt_markdown.dart';
import 'package:alera/src/design_system/compat/legacy_material_scope.dart';

/// Builds the widget for a Markdown image. [source] is the raw URL or path,
/// and [width] and [height] come from a `WxH` alt text when present.
typedef AleraMarkdownImageBuilder = Widget Function(
  BuildContext context,
  String source,
  double? width,
  double? height,
);

/// Builds the widget for a fenced code block. [closed] stays false until the
/// closing fence arrives, as in a reply that is still streaming.
typedef AleraMarkdownCodeBuilder = Widget Function(
  BuildContext context,
  String language,
  String code,
  bool closed,
);

/// Read-only Markdown drawn with Alera's type scale and tokens.
///
/// Selection belongs to the caller: wrap one `SelectionArea` around the page
/// or timeline instead of one per view, so a selection can span several
/// messages. Links are reported through [onLinkTap] and never opened here.
/// Images are not fetched unless [imageBuilder] does it; without one each
/// image draws as a muted icon. Fenced code renders as an [AleraCodeBlock]
/// unless [codeBuilder] takes over, and tables offer to copy themselves as
/// text. [style] is merged over the default body
/// style (`bodyMedium` in `foreground`).
class const AleraMarkdownView({
  super.key,
  required final String data,
  final ValueChanged<String>? onLinkTap,
  final AleraMarkdownImageBuilder? imageBuilder,
  final AleraMarkdownCodeBuilder? codeBuilder,
  final TextStyle? style,

  /// App tokens Markdown does not define, such as invoked skills, drawn
  /// outside code and link labels.
  final List<AleraMarkdownInlineToken> inlineTokens =
      const <AleraMarkdownInlineToken>[],

  /// Draws each block quote as an inset card, as a sent message shows the
  /// response it quotes.
  final bool quoteCards = false,

  /// Whether [data] is still growing. The look is the same; only the part of
  /// the text that can still change is parsed again at each update.
  final bool streaming = false,
}) extends StatefulWidget {
  @override
  State<AleraMarkdownView> createState() => _AleraMarkdownViewState();
}

/// An app token inside Markdown text: [pattern] finds it and [build] draws
/// each match in the run's [TextStyle].
final class const AleraMarkdownInlineToken({
  required final RegExp pattern,
  required final InlineSpan Function(
    BuildContext context,
    Match match,
    TextStyle style,
  )
  build,
});

// The package compares its theme by identity and re-parses the whole document
// whenever it changes. `Theme.of` returns an equal but new object once a few
// other themes were in use, as the ones inside tables are, so the theme is
// kept by the value of the only input it has.
(TextTheme, GptMarkdownThemeData)? _markdownTheme;

GptMarkdownThemeData _markdownThemeFor(ThemeData theme) {
  final text = theme.textTheme;
  final kept = _markdownTheme;
  if (kept != null && kept.$1 == text) return kept.$2;
  final built = _buildMarkdownTheme(text);
  _markdownTheme = (text, built);
  return built;
}

GptMarkdownThemeData _buildMarkdownTheme(TextTheme text) {
  return GptMarkdownThemeData(
    brightness: .dark,
    h1: text.titleLarge,
    h2: text.titleMedium?.copyWith(fontWeight: .w600),
    h3: text.titleSmall?.copyWith(fontWeight: .w600),
    h4: text.bodyMedium?.copyWith(fontWeight: .w600),
    h5: text.bodySmall?.copyWith(
      color: AleraTokens.foreground,
      fontWeight: .w600,
    ),
    h6: text.bodySmall?.copyWith(
      color: AleraTokens.foregroundMuted,
      fontWeight: .w600,
    ),
    hrLineColor: AleraTokens.borderSubtle,
    hrLinePadding: const .symmetric(vertical: AleraTokens.space4),
    linkColor: AleraTokens.info,
    linkHoverColor: AleraTokens.foreground,
    highlightColor: AleraTokens.accentSubtle,
    autoAddDividerLineAfterH1: false,
    inlineCode: InlineCodeStyle(
      fontFamily: AleraTokens.monoStyle.fontFamily,
      color: AleraTokens.foreground,
      backgroundColor: AleraTokens.accentSubtle,
      borderColor: AleraTokens.borderSubtle,
      borderRadius: const .circular(AleraTokens.radiusXs),
    ),
  );
}

class _AleraMarkdownViewState extends State<AleraMarkdownView> {
  // Stays true once the text is complete, so finishing does not replace the
  // widgets inside it.
  late bool _streamed = widget.streaming;

  @override
  void didUpdateWidget(covariant AleraMarkdownView oldWidget) {
    super.didUpdateWidget(oldWidget);
    _streamed = _streamed || widget.streaming;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final bodyStyle = (theme.textTheme.bodyMedium ?? const TextStyle())
        .copyWith(color: AleraTokens.foreground, height: 1.45)
        .merge(widget.style);
    final quoteBuilder = widget.quoteCards ? _buildQuoteCard : null;
    final inlinePatterns = widget.inlineTokens.isEmpty
        ? null
        : <InlinePattern>[
            for (final token in widget.inlineTokens)
              InlinePattern(
                pattern: token.pattern,
                builder: (context, match, style) =>
                    token.build(context, match, style),
              ),
          ];
    return GptMarkdownTheme(
      gptThemeData: _markdownThemeFor(theme),
      child: DefaultTextStyle(
        style: bodyStyle,
        child: LegacyMaterialScope(
          child: _streamed
              ? AleraMarkdownStreamingBody(
                  data: widget.data,
                  streaming: widget.streaming,
                  config: GptMarkdownConfig(
                    style: bodyStyle,
                    onLinkTap: _handleLinkTap,
                    imageBuilder: _buildImage,
                    codeBuilder: _buildCode,
                    tableBuilder: _buildTable,
                    blockQuoteBuilder: quoteBuilder,
                    inlinePatterns: inlinePatterns,
                  ),
                )
              : GptMarkdown(
                  widget.data,
                  style: bodyStyle,
                  onLinkTap: _handleLinkTap,
                  imageBuilder: _buildImage,
                  codeBuilder: _buildCode,
                  tableBuilder: _buildTable,
                  blockQuoteBuilder: quoteBuilder,
                  inlinePatterns: inlinePatterns,
                ),
        ),
      ),
    );
  }

  // The package keeps its parsed spans, and the callbacks captured in them,
  // until the text changes; reading `widget` at call time keeps them current.
  void _handleLinkTap(String url, String title) => widget.onLinkTap?.call(url);

  Widget _buildImage(
    BuildContext context,
    String source,
    double? width,
    double? height,
  ) {
    final builder = widget.imageBuilder;
    if (builder != null) {
      return builder(context, source, width, height);
    }
    return const Icon(
      AleraIcons.viewImage,
      size: AleraTokens.iconLg,
      color: AleraTokens.foregroundMuted,
      semanticLabel: 'Image',
    );
  }

  Widget _buildQuoteCard(
    BuildContext context,
    Widget content,
    BlockQuoteStyle style,
  ) => Container(
    key: const ValueKey<String>('alera-markdown-quote-card'),
    width: double.infinity,
    margin: const EdgeInsets.symmetric(vertical: AleraTokens.space4),
    padding: const EdgeInsets.symmetric(
      horizontal: AleraTokens.space8,
      vertical: AleraTokens.space6,
    ),
    decoration: BoxDecoration(
      color: AleraTokens.bg,
      borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
      border: Border.all(color: AleraTokens.borderSubtle),
    ),
    child: DefaultTextStyle.merge(
      style: const TextStyle(color: AleraTokens.foregroundMuted),
      child: content,
    ),
  );

  Widget _buildTable(
    BuildContext context,
    List<CustomTableRow> rows,
    TextStyle style,
    GptMarkdownConfig config,
  ) => AleraMarkdownTable(rows: rows, config: config);

  Widget _buildCode(
    BuildContext context,
    String info,
    String code,
    bool closed,
  ) {
    // The language is the first word of the fence's info string.
    final language = info.trim().split(RegExp(r'\s')).first;
    // The parser keeps the newline before the closing fence, which would
    // otherwise render as an empty last line.
    final source = code.endsWith('\n')
        ? code.substring(0, code.length - 1)
        : code;
    final builder = widget.codeBuilder;
    if (builder != null) {
      return builder(context, language, source, closed);
    }
    return AleraCodeBlock(code: source, language: language);
  }
}
