import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_request_cards.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

AgentChatRequest _request(Map<String, Object?> json) =>
    AgentChatRequest.fromJson(<String, Object?>{'requestId': 'req-1', ...json});

Widget _host(Widget card) => MaterialApp(
  theme: buildAleraDarkTheme(),
  home: Scaffold(body: SingleChildScrollView(child: card)),
);

void main() {
  testWidgets('names characters that would hide part of the command', (
    tester,
  ) async {
    final request = _request(<String, Object?>{
      'kind': 'commandExecutionApproval',
      'command': 'ls\u202E; rm -rf x',
      'path': '/work/a\u200Bb',
      'detail': 'Lists\u2066 files',
      'decisions': <Object?>['accept', 'decline'],
    });
    await tester.pumpWidget(
      _host(
        AgentChatApprovalCard(
          request: request,
          responding: false,
          enabled: true,
          onDecision: (_) {},
        ),
      ),
    );
    expect(find.textContaining('U+202E', findRichText: true), findsOneWidget);
    expect(find.textContaining('U+200B', findRichText: true), findsOneWidget);
    expect(find.textContaining('U+2066', findRichText: true), findsOneWidget);
  });
}
