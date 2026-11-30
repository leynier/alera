import 'package:alera_mobile/src/design_system/markdown/alera_markdown_view.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_tab_body_support.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pump(WidgetTester tester, ValueChanged<String>? onQuote) =>
    tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(platform: TargetPlatform.android),
        home: Scaffold(
          body: AleraMarkdownView(
            data: 'Hello world from the agent',
            imageBuilder: (_, _, _, _) => const SizedBox(),
            onLinkTap: (_) {},
            onQuote: onQuote,
          ),
        ),
      ),
    );

void main() {
  testWidgets('selected reply text offers Quote, which hands it over', (
    tester,
  ) async {
    final quoted = <String>[];
    await _pump(tester, quoted.add);
    await tester.longPress(find.textContaining('Hello', findRichText: true));
    await tester.pumpAndSettle();
    expect(find.text(aleraMarkdownQuoteLabel), findsOneWidget);
    await tester.tap(find.text(aleraMarkdownQuoteLabel));
    await tester.pumpAndSettle();
    expect(quoted, hasLength(1));
    expect(quoted.single.trim(), isNotEmpty);
    expect('Hello world from the agent', contains(quoted.single.trim()));
  });

  testWidgets('without a draft to quote into, no Quote', (tester) async {
    await _pump(tester, null);
    await tester.longPress(find.textContaining('Hello', findRichText: true));
    await tester.pumpAndSettle();
    expect(find.text(aleraMarkdownQuoteLabel), findsNothing);
  });

  testWidgets('quoting fills the draft and focuses the composer', (
    tester,
  ) async {
    final composer = TextEditingController(text: 'My question');
    final focus = FocusNode();
    addTearDown(composer.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: TextField(controller: composer, focusNode: focus),
        ),
      ),
    );
    agentChatQuoteIntoComposer(composer, focus, 'Use the cache');
    await tester.pump();
    expect(composer.text, 'My question\n\n> Use the cache\n\n');
    expect(composer.selection.baseOffset, composer.text.length);
    expect(focus.hasFocus, isTrue);
  });
}
