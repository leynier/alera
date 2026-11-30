import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer_controls.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_message_views.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_reply.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_controller.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const AgentChatComposerSettings _settings = AgentChatComposerSettings(
  provider: 'codex',
  providerInstanceId: 'codex',
  session: AgentChatSession(status: AgentChatSessionStatus.ready),
  providers: <AgentChatProviderInstance>[],
  canSwitchProvider: true,
  configuring: false,
  catalog: AgentChatCatalogState.loading,
);

final AgentChatItem _response = AgentChatItem.fromJson(<String, Object?>{
  'itemId': 'm1',
  'turnId': 'turn-1',
  'type': 'assistant_message',
  'status': 'completed',
  'createdAt': '2026-10-12T10:00:00Z',
  'updatedAt': '2026-10-12T10:00:00Z',
  'text': '## Plan\n\nFirst, **rename** the parser.\nThen run the tests.',
});

Widget _app(Widget child) => MaterialApp(
  theme: buildAleraDarkTheme(),
  home: Scaffold(body: child),
);

void main() {
  test('a reply leads with the response opening and its item id', () {
    expect(
      agentChatReplyMessage(_response, 'Why rename it?'),
      '> Replying to your earlier message (item m1):\n'
      '> Plan First, rename the parser. Then run the tests.\n\n'
      'Why rename it?',
    );
  });

  testWidgets('Reply on a response starts a reply', (tester) async {
    final replies = <AgentChatItem>[];
    await tester.pumpWidget(
      _app(
        AgentChatAssistantMessageView(
          item: _response,
          onOpenLink: (_) {},
          onReply: replies.add,
        ),
      ),
    );
    final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await gesture.addPointer(location: tester.getCenter(find.text('Plan')));
    await tester.pump();
    await tester.tap(find.byTooltip('Reply'));
    expect(replies.single.id, 'm1');
  });

  testWidgets('the composer sends the quote and clears the reply', (
    tester,
  ) async {
    final composer = TerminalComposerController();
    final reply = AgentChatReply();
    addTearDown(composer.dispose);
    addTearDown(reply.dispose);
    final sent = <String>[];
    await tester.pumpWidget(
      _app(
        Align(
          alignment: Alignment.bottomCenter,
          child: AgentChatComposer(
            controller: composer,
            workspaceId: 'ws-1',
            chatId: 'chat-1',
            settings: _settings,
            usage: const AgentChatUsage(),
            canSend: true,
            busy: false,
            canInterrupt: false,
            interrupting: false,
            hintText: 'Message the agent',
            promptHistory: () => const <String>[],
            onSend: (text, _, {steer = false}) {
              sent.add(text);
              return true;
            },
            onInterrupt: () {},
            onConfigure: (_) {},
            onChoose: (_, _) {},
            onOpenFile: (_) {},
            reply: reply,
          ),
        ),
      ),
    );
    reply.replyTo(_response, focus: composer.focusNode);
    await tester.pump();
    expect(find.text('Replying to Response'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'Why?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();

    expect(sent.single, startsWith('> Replying to your earlier message'));
    expect(sent.single, endsWith('\n\nWhy?'));
    expect(reply.value, isNull);
    expect(find.text('Replying to Response'), findsNothing);
  });

  testWidgets('a quote in a sent message draws as an inset card', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(
        const AgentChatMarkdown(
          data: '> quoted text\n\nMy question',
          userMessage: true,
        ),
      ),
    );
    expect(
      find.byKey(const ValueKey<String>('alera-markdown-quote-card')),
      findsOneWidget,
    );
  });

  testWidgets('a sent message shows the spaces it was typed with', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(
        const AgentChatMarkdown(data: 'Plan\n    indented', userMessage: true),
      ),
    );
    expect(
      find.textContaining('\u00a0\u00a0\u00a0\u00a0indented'),
      findsOneWidget,
    );
  });
}
