import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_mcp_sign_in_card.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_request_error.dart';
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
  bool pastes = false,
}) async {
  final client = FakeAgentChatClient(
    capabilities: <String>{
      'agentChatV1',
      AgentChatWire.mcpSignInCapability,
      if (pastes) AgentChatWire.mcpSignInCompleteCapability,
    },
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

  group('the sign-in sheet', () {
    const callback = 'http://127.0.0.1:4567/callback?code=c&state=s';
    final field = find.byKey(
      const ValueKey<String>('agent-chat-mcp-sign-in-callback'),
    );
    final finish = find.byKey(
      const ValueKey<String>('agent-chat-mcp-sign-in-finish'),
    );

    Future<(FakeAgentChatClient, List<Uri>)> openSheet(
      WidgetTester tester,
    ) async {
      final (client, opened) = await _pump(
        tester,
        completesOnHost: true,
        pastes: true,
      );
      await tester.tap(find.text('Sign In'));
      await tester.pumpAndSettle();
      expect(client.payloadsOf(AgentChatWire.mcpSignIn), isEmpty);
      expect(field, findsNothing);
      await tester.tap(find.text('Open Sign-In Page'));
      await tester.pumpAndSettle();
      return (client, opened);
    }

    testWidgets('opens the page and finishes with the pasted address', (
      tester,
    ) async {
      final (client, opened) = await openSheet(tester);
      expect(
        client.payloadsOf(AgentChatWire.mcpSignIn).single['server'],
        'docs',
      );
      expect(opened, <Uri>[Uri.parse(_authorize)]);
      client.handlers[AgentChatWire.mcpSignInComplete] = (_) =>
          <String, Object?>{'signedIn': true};

      await tester.enterText(field, callback);
      await tester.pump();
      await tester.tap(finish);
      await tester.pumpAndSettle();

      final payload = client.payloadsOf(AgentChatWire.mcpSignInComplete).single;
      expect(payload['callbackUrl'], callback);
      expect(payload['chatId'], 'chat-1');
      expect(find.text('Open Sign-In Page'), findsNothing);
      expect(find.text('Signed in to docs.'), findsOneWidget);
    });

    testWidgets('a wrong address keeps the field and says why', (tester) async {
      final (client, _) = await openSheet(tester);
      client.handlers[AgentChatWire.mcpSignInComplete] = (_) =>
          throw RuntimeRequestError(
            "That isn't the address from this sign-in.",
            code: 'mcpSignInWrongAddress',
          );

      await tester.enterText(field, 'http://elsewhere.example/');
      await tester.pump();
      await tester.tap(finish);
      await tester.pumpAndSettle();

      expect(find.textContaining("isn't the address"), findsOneWidget);
      expect(field, findsOneWidget);
    });

    testWidgets('an expired sign-in starts again from the page button', (
      tester,
    ) async {
      final (client, _) = await openSheet(tester);
      client.handlers[AgentChatWire.mcpSignInComplete] = (_) =>
          throw RuntimeRequestError(
            'This sign-in to docs has ended. Start it again.',
            code: 'mcpSignInExpired',
          );

      await tester.enterText(field, callback);
      await tester.pump();
      await tester.tap(finish);
      await tester.pumpAndSettle();

      expect(find.textContaining('has ended'), findsOneWidget);
      expect(field, findsNothing);
      await tester.tap(find.text('Open Sign-In Page'));
      await tester.pumpAndSettle();
      expect(client.payloadsOf(AgentChatWire.mcpSignIn), hasLength(2));
    });

    testWidgets('Cancel closes the sheet without a sign-in', (tester) async {
      await openSheet(tester);

      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();

      expect(find.text('Open Sign-In Page'), findsNothing);
      expect(find.textContaining('Signed in'), findsNothing);
    });
  });
}
