import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_request_cards.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a form offers its choices and a typed companion answer', (
    tester,
  ) async {
    final responses = <(AgentChatElicitationAction, Map<String, Object?>?)>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: buildAleraDarkTheme(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: AgentChatElicitationCard(
              request: AgentChatRequest.fromJson(<String, Object?>{
                'requestId': 'req-1',
                'kind': 'mcpElicitationApproval',
                'elicitation': <String, Object?>{
                  'mode': 'form',
                  'schema': <String, Object?>{
                    'type': 'object',
                    'required': <Object?>['color'],
                    'properties': <String, Object?>{
                      'color': <String, Object?>{
                        'type': 'string',
                        'title': 'Color',
                        'oneOf': <Object?>[
                          <String, Object?>{'const': 'red', 'title': 'Red'},
                          <String, Object?>{'const': 'blue', 'title': 'Blue'},
                        ],
                      },
                      'color__other': <String, Object?>{'type': 'string'},
                      'tags': <String, Object?>{
                        'type': 'array',
                        'title': 'Tags',
                        'items': <String, Object?>{
                          'enum': <Object?>['a', 'b'],
                        },
                      },
                    },
                  },
                },
              }),
              responding: false,
              enabled: true,
              onRespond: (action, content) => responses.add((action, content)),
            ),
          ),
        ),
      ),
    );

    FilledButton accept() => tester.widget<FilledButton>(
      find.widgetWithText(FilledButton, 'Accept'),
    );
    expect(find.text('Color *'), findsOneWidget);
    expect(accept().onPressed, isNull, reason: 'the color is required');

    await tester.tap(find.text('Red'));
    await tester.tap(find.text('Blue'));
    await tester.tap(find.text('a'));
    await tester.tap(find.text('b'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Accept'));
    expect(responses.single.$2, <String, Object?>{
      'color': 'blue',
      'tags': <String>['a', 'b'],
    });

    responses.clear();
    await tester.tap(find.text('Blue'));
    await tester.enterText(find.widgetWithText(TextField, 'Other'), 'green');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Accept'));
    expect(responses.single.$2, <String, Object?>{
      'color__other': 'green',
      'tags': <String>['a', 'b'],
    });
  });
}
