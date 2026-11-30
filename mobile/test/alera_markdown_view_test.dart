import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/alera_preview.dart';
import 'package:alera_mobile/src/design_system/markdown/alera_code_highlight.dart';
import 'package:alera_mobile/src/design_system/markdown/alera_markdown_view.dart';
import 'package:alera_mobile/src/design_system/markdown/alera_markdown_view.preview.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Markdown View preview renders within its phone viewport', (
    tester,
  ) async {
    const preview = AleraPreview();
    await tester.binding.setSurfaceSize(const Size(1200, 1200));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      MaterialApp(
        home: UnconstrainedBox(
          child: SizedBox.fromSize(
            size: preview.size,
            child: Builder(
              builder: (context) => preview.theme!().apply(
                context,
                preview.wrapper!(aleraMarkdownViewPreview()),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(find.byType(AleraMarkdownView), findsOneWidget);
    expect(
      find.textContaining('Workspace Guide', findRichText: true),
      findsWidgets,
    );
    expect(find.textContaining('# Workspace Guide'), findsNothing);
    expect(
      find.textContaining("print('Hello from Alera')", findRichText: true),
      findsWidgets,
    );
  });

  Future<void> pumpMarkdown(WidgetTester tester, String data) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AleraMarkdownView(
            data: data,
            imageBuilder: (_, _, _, _) => const SizedBox(),
            onLinkTap: (_) {},
          ),
        ),
      ),
    );
    await tester.pump();
  }

  Iterable<TextStyle?> styles(InlineSpan span) sync* {
    yield span.style;
    if (span is TextSpan) {
      for (final child in span.children ?? const <InlineSpan>[]) {
        yield* styles(child);
      }
    }
  }

  testWidgets('a finished fence in a known language is colored', (
    tester,
  ) async {
    await pumpMarkdown(tester, '```dart\nfinal answer = 42; // done\n```');
    final colors = <Color?>{
      for (final rich in tester.widgetList<RichText>(find.byType(RichText)))
        for (final style in styles(rich.text)) style?.color,
    };
    expect(colors, contains(AleraTokens.syntaxKeyword));
    expect(colors, contains(AleraTokens.warning));
    expect(aleraHighlightCode('x', 'not-a-language'), isNull);
    expect(aleraHighlightCode('ls -la', 'sh'), isNotNull);
  });

  testWidgets('a math fence is typeset, not shown as code', (tester) async {
    await pumpMarkdown(tester, '```math\n\\frac{a}{b}\n```');
    expect(tester.takeException(), isNull);
    expect(
      find.byWidgetPredicate((widget) => '${widget.runtimeType}' == 'Math'),
      findsOneWidget,
    );
    expect(find.text('math'), findsNothing);
  });
}
