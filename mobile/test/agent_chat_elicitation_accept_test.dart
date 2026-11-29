import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_request_dock.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

AgentChatRequest _elicitation(Map<String, Object?> schema) =>
    AgentChatRequest.fromJson(<String, Object?>{
      'requestId': 'elicit-1',
      'kind': 'mcp_elicitation_approval',
      'createdAt': '2026-10-12T10:00:00Z',
      'title': 'GitHub needs input',
      'elicitation': <String, Object?>{
        'mode': 'form',
        'message': 'Pick a reviewer',
        'schema': schema,
      },
    });

Future<void> _pump(
  WidgetTester tester,
  AgentChatRequest request, [
  List<AgentChatResponse>? responses,
]) => tester.pumpWidget(
  MaterialApp(
    home: Scaffold(
      body: SingleChildScrollView(
        child: AgentChatRequestDock(
          requests: <AgentChatRequest>[request],
          enabled: true,
          respondingRequestIds: const <String>{},
          onRespond: (_, response) async => responses?.add(response),
          typing: AgentChatTypingClock(),
        ),
      ),
    ),
  ),
);

void main() {
  testWidgets('a confirmation offers Accept', (tester) async {
    await _pump(tester, _elicitation(<String, Object?>{'properties': {}}));
    expect(find.widgetWithText(FilledButton, 'Accept'), findsOneWidget);
  });

  testWidgets('a form the phone cannot fill offers no Accept', (tester) async {
    await _pump(
      tester,
      _elicitation(<String, Object?>{
        'properties': <String, Object?>{
          'reviewers': <String, Object?>{'type': 'array'},
        },
      }),
    );
    expect(find.widgetWithText(FilledButton, 'Accept'), findsNothing);
    expect(find.text('This request cannot be filled in here.'), findsOneWidget);
    expect(find.text('Decline'), findsOneWidget);
  });

  testWidgets('a choice form submits the picked value or the typed one', (
    tester,
  ) async {
    final responses = <AgentChatResponse>[];
    await _pump(
      tester,
      _elicitation(<String, Object?>{
        'required': <Object?>['reviewer'],
        'properties': <String, Object?>{
          'reviewer': <String, Object?>{
            'type': 'string',
            'title': 'Reviewer',
            'enum': <Object?>['ana', 'ben'],
            'enumNames': <Object?>['Ana', 'Ben'],
          },
          'reviewer_other': <String, Object?>{'type': 'string'},
        },
      }),
      responses,
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Submit'));
    await tester.pump();
    expect(find.text('Choose an answer'), findsOneWidget);
    expect(responses, isEmpty);

    await tester.tap(find.text('Ben'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Submit'));
    await tester.pump();
    final picked = responses.single as AgentChatElicitationResponse;
    expect(picked.content, <String, Object?>{'reviewer': 'ben'});
  });
}
