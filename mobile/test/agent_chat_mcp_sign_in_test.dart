import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_mcp_sign_in_card.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support/fake_agent_chat_client.dart';

const _authorize = 'https://auth.example/authorize?state=s';

AgentChatItem _notice(String status) =>
    AgentChatItem.fromJson(<String, Object?>{
      'itemId': 'notice-1',
      'type': 'notice',
      'status': 'completed',
      'createdAt': '2026-11-29T10:00:00Z',
      'updatedAt': '2026-11-29T10:00:00Z',
      'title': 'MCP server docs failed to start.',
      'data': <String, Object?>{
        'mcpSignIn': <String, Object?>{'server': 'docs', 'status': status},
      },
    });

Future<(FakeAgentChatClient, List<Uri>)> _pump(
  WidgetTester tester, {
  required bool completesOnHost,
  String status = 'required',
}) async {
  final client = FakeAgentChatClient(
    capabilities: <String>{'agentChatV1', AgentChatWire.mcpSignInCapability},
  );
  client.handlers[AgentChatWire.mcpSignIn] = (_) => <String, Object?>{
    'authorizationUrl': _authorize,
    'completesOnHost': completesOnHost,
    'signedIn': false,
  };
  final opened = <Uri>[];
  final item = _notice(status);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        mobileAgentChatClientProvider('host')
            .overrideWith((ref) async => client),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: AgentChatScope(
            hostId: 'host',
            workspaceId: 'workspace-1',
            chatId: 'chat-1',
            cwd: null,
            child: AgentChatMcpSignInCard(
              item: item,
              signIn: AgentChatMcpSignIn.fromItem(item)!,
              openUrl: (url) async {
                opened.add(url);
                return true;
              },
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (client, opened);
}

void main() {
  testWidgets('a page the phone can finish opens in its browser', (
    tester,
  ) async {
    final (client, opened) = await _pump(tester, completesOnHost: false);

    await tester.tap(find.text('Sign In'));
    await tester.pumpAndSettle();

    final payload = client.payloadsOf(AgentChatWire.mcpSignIn).single;
    expect(payload['server'], 'docs');
    expect(payload['chatId'], 'chat-1');
    expect(opened, <Uri>[Uri.parse(_authorize)]);
    expect(find.text('Copy Link'), findsNothing);
  });

  testWidgets('a page only the host can finish is offered to copy', (
    tester,
  ) async {
    final (_, opened) = await _pump(tester, completesOnHost: true);

    await tester.tap(find.text('Sign In'));
    await tester.pumpAndSettle();

    expect(opened, isEmpty);
    expect(find.text('Copy Link'), findsOneWidget);
    expect(find.textContaining('machine running the agent'), findsOneWidget);
  });

  testWidgets('a signed-in notice offers no sign-in', (tester) async {
    await _pump(tester, completesOnHost: false, status: 'signedIn');

    expect(find.textContaining('Signed in to docs.'), findsOneWidget);
    expect(find.text('Sign In'), findsNothing);
  });
}
