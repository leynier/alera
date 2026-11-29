import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/domain/agent_chat_text_links.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_message_actions.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_message_view.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_skill_chips.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

AgentChatItem _item(AgentChatItemType type, String text) => AgentChatItem(
  id: 'item-1',
  type: type,
  status: AgentChatItemStatus.completed,
  createdAt: DateTime.utc(2026, 10, 12, 14, 5),
  updatedAt: DateTime.utc(2026, 10, 12, 14, 5),
  text: text,
);

Future<void> _pump(
  WidgetTester tester,
  Widget child, {
  bool use24Hour = false,
}) => tester.pumpWidget(
  ProviderScope(
    child: MaterialApp(
      home: MediaQuery(
        data: MediaQueryData(alwaysUse24HourFormat: use24Hour),
        child: Scaffold(body: child),
      ),
    ),
  ),
);

void main() {
  group('agentChatTextLinks', () {
    String read(String text) => agentChatTextLinks(text)
        .map((run) => run.link == null ? run.text : '[${run.text}|${run.link}]')
        .join();

    test('finds bare web and chat links without trailing punctuation', () {
      expect(
        read('See https://example.test/a?b=1. Then (https://x.test/y).'),
        'See [https://example.test/a?b=1|https://example.test/a?b=1]. '
        'Then ([https://x.test/y|https://x.test/y]).',
      );
      expect(
        read('open alera-chat://v1/c1?workspace=w1, please'),
        'open [alera-chat://v1/c1?workspace=w1|'
        'alera-chat://v1/c1?workspace=w1], please',
      );
      expect(
        read('https://en.wikipedia.org/wiki/T3_(protocol) ok'),
        '[https://en.wikipedia.org/wiki/T3_(protocol)|'
        'https://en.wikipedia.org/wiki/T3_(protocol)] ok',
      );
    });

    test('shows a Markdown link by its label', () {
      expect(
        read('Read [the notes](docs/notes.md:12) first'),
        'Read [the notes|docs/notes.md:12] first',
      );
    });

    test('leaves plain text as one run', () {
      expect(agentChatTextLinks('no links here'), hasLength(1));
      expect(agentChatTextLinks('ftp://old.test'), hasLength(1));
    });
  });

  group('agentChatMessageTimeLabel', () {
    testWidgets('follows the 24-hour setting and dates older messages', (
      tester,
    ) async {
      late BuildContext captured;
      await _pump(
        tester,
        Builder(
          builder: (context) {
            captured = context;
            return const SizedBox();
          },
        ),
        use24Hour: true,
      );
      final sent = DateTime(2026, 10, 12, 14, 5);
      expect(
        agentChatMessageTimeLabel(
          captured,
          sent,
          now: DateTime(2026, 10, 12, 18),
        ),
        '14:05',
      );
      expect(
        agentChatMessageTimeLabel(
          captured,
          sent,
          now: DateTime(2026, 10, 13, 9),
        ),
        'Oct 12, 14:05',
      );
      expect(
        agentChatMessageTimeLabel(captured, sent, now: DateTime(2027, 1, 2)),
        'Oct 12, 2026, 14:05',
      );
      await _pump(
        tester,
        Builder(
          builder: (context) {
            captured = context;
            return const SizedBox();
          },
        ),
      );
      expect(
        agentChatMessageTimeLabel(
          captured,
          sent,
          now: DateTime(2026, 10, 12, 18),
        ),
        '2:05 PM',
      );
    });
  });

  testWidgets('a finished reply offers Share, a prompt does not', (
    tester,
  ) async {
    await _pump(
      tester,
      AgentChatAssistantMessage(
        item: _item(AgentChatItemType.assistantMessage, 'Done'),
      ),
    );
    expect(find.byTooltip('Share Reply'), findsOneWidget);
    await _pump(
      tester,
      AgentChatUserMessage(item: _item(AgentChatItemType.userMessage, 'Hi')),
    );
    expect(find.byTooltip('Share Reply'), findsNothing);
    expect(find.byTooltip('Copy Message'), findsOneWidget);
  });

  testWidgets('links in a sent prompt are tappable spans', (tester) async {
    await _pump(
      tester,
      const AgentChatUserBubbleText(
        text: 'Check https://example.test/page now',
        collapsed: false,
      ),
    );
    final rich = tester.widget<RichText>(
      find.descendant(
        of: find.byType(AgentChatUserBubbleText),
        matching: find.byType(RichText),
      ),
    );
    TextSpan? link;
    rich.text.visitChildren((span) {
      if (span is TextSpan && span.recognizer is TapGestureRecognizer) {
        link = span;
      }
      return true;
    });
    expect(link?.text, 'https://example.test/page');
  });
}
