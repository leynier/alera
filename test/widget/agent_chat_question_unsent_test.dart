import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_timeline_sessions.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_request_dock.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_controller.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

AgentChatRequest _request(String id, List<Object?> questions) =>
    AgentChatRequest.fromJson(<String, Object?>{
      'requestId': id,
      'kind': 'toolUserInput',
      'questions': questions,
    });

final AgentChatRequest _textQuestions = _request('r1', <Object?>[
  <String, Object?>{'id': 'name', 'question': 'Name the service'},
  <String, Object?>{
    'id': 'port',
    'question': 'Which port?',
    'initialAnswer': '8080',
  },
]);

void main() {
  late TerminalComposerController composer;
  late List<AgentChatResponse> responses;
  late ProviderContainer container;

  setUp(() {
    composer = TerminalComposerController();
    responses = <AgentChatResponse>[];
    container = ProviderContainer();
  });
  tearDown(() {
    composer.dispose();
    container.dispose();
  });

  AgentChatTimelineSession session() =>
      container.read(agentChatTimelineSessionsProvider).of('chat-1');

  Future<void> pump(WidgetTester tester, List<AgentChatRequest> requests) =>
      tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            theme: buildAleraDarkTheme(),
            home: Scaffold(
              body: Column(
                mainAxisAlignment: MainAxisAlignment.end,
                children: <Widget>[
                  if (requests.isNotEmpty)
                    AgentChatRequestDock(
                      chatId: 'chat-1',
                      requests: requests,
                      respondingRequestIds: const <String>{},
                      enabled: true,
                      onRespond: (_, response) async => responses.add(response),
                      composer: composer,
                    ),
                  TextField(controller: composer.textController),
                ],
              ),
            ),
          ),
        ),
      );

  void carry(List<AgentChatRequest> previous) => carryAgentChatUnsentAnswers(
    session: session(),
    previous: previous,
    next: const <AgentChatRequest>[],
    composer: composer,
  );

  testWidgets('a multi-select can be submitted with nothing checked', (
    tester,
  ) async {
    await pump(tester, <AgentChatRequest>[
      _request('r1', <Object?>[
        <String, Object?>{
          'id': 'langs',
          'question': 'Which languages?',
          'multiSelect': true,
          'options': <Object?>['Dart', 'Rust'],
        },
      ]),
    ]);
    await tester.tap(find.widgetWithText(FilledButton, 'Submit'));
    await tester.pump();
    expect(
      (responses.single as AgentChatUserInputResponse).answers,
      <String, List<String>>{'langs': <String>[]},
    );
  });

  testWidgets('typed answers move to the draft when Stop cancels', (
    tester,
  ) async {
    composer.textController.text = 'Earlier draft';
    await pump(tester, <AgentChatRequest>[_textQuestions]);
    await tester.enterText(find.byType(TextField).first, 'billing');
    await tester.pump();

    carry(<AgentChatRequest>[_textQuestions]);
    await pump(tester, const <AgentChatRequest>[]);

    // The second answer is the unedited suggestion, so it stays behind.
    expect(composer.textController.text, 'Earlier draft\n\nbilling');
    expect(session().unsentAnswers, isEmpty);
  });

  testWidgets('a question answered here does not come back as a draft', (
    tester,
  ) async {
    await pump(tester, <AgentChatRequest>[_textQuestions]);
    await tester.enterText(find.byType(TextField).first, 'billing');
    await tester.pump();
    await tester.tap(find.widgetWithText(OutlinedButton, 'Skip'));
    await tester.pump();

    carry(<AgentChatRequest>[_textQuestions]);
    expect(composer.textController.text, isEmpty);
  });
}
