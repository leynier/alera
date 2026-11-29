import 'dart:async';

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_mcp_sign_in_row.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_timeline_context.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _authorize = 'https://auth.example/authorize?state=s';

final class _SignInLifecycle extends AgentChatLifecycleRepository {
  _SignInLifecycle({this.supported = true});

  final bool supported;
  final List<(String, String)> starts = <(String, String)>[];
  Completer<AgentChatMcpSignInStart>? answer;

  @override
  Future<bool> supports(String capability) async =>
      supported && capability == AgentChatWire.mcpSignInCapability;

  @override
  Future<AgentChatMcpSignInStart> mcpSignIn(
    AgentChatRef chat, {
    required String requestId,
    required String server,
  }) {
    starts.add((chat.chatId, server));
    return (answer = Completer<AgentChatMcpSignInStart>()).future;
  }
}

AgentChatItem _notice(String status, {String? error}) =>
    AgentChatItem.fromJson(<String, Object?>{
      'itemId': 'notice-1',
      'type': 'notice',
      'status': 'completed',
      'createdAt': '2026-11-29T10:00:00Z',
      'updatedAt': '2026-11-29T10:00:00Z',
      'title': 'MCP server docs failed to start.',
      'data': <String, Object?>{
        'mcpSignIn': <String, Object?>{
          'server': 'docs',
          'status': status,
          'error': ?error,
        },
      },
    });

Future<List<String>> _pump(
  WidgetTester tester,
  _SignInLifecycle lifecycle,
  AgentChatItem item,
) async {
  final opened = <String>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        agentChatLifecycleRepositoryProvider.overrideWithValue(lifecycle),
        agentChatIdGeneratorProvider.overrideWithValue(() => 'sign-in-1'),
      ],
      child: MaterialApp(
        theme: buildAleraDarkTheme(),
        home: Scaffold(
          body: AgentChatMcpSignInRow(
            item: item,
            message: 'MCP server docs failed to start.',
            actions: AgentChatTimelineActions(
              chatId: 'chat-1',
              workspaceId: 'ws-1',
              onRetrySend: (_) {},
              onEditSend: (_) {},
              onOpenLink: opened.add,
              onOpenFile: (_) {},
              onImplementPlan: () {},
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pump();
  await tester.pump();
  return opened;
}

void main() {
  testWidgets('Sign In starts the agent sign-in and opens its page', (
    tester,
  ) async {
    final lifecycle = _SignInLifecycle();
    final opened = await _pump(tester, lifecycle, _notice('required'));

    await tester.tap(find.text('Sign In'));
    await tester.pump();
    expect(lifecycle.starts, <(String, String)>[('chat-1', 'docs')]);
    lifecycle.answer!.complete(
      AgentChatMcpSignInStart(authorizationUrl: Uri.parse(_authorize)),
    );
    await tester.pumpAndSettle();

    expect(opened, <String>[_authorize]);
    expect(find.text('Copy Link'), findsOneWidget);
    expect(find.textContaining('machine running the agent'), findsOneWidget);
  });

  testWidgets('a failed start says why and a signed-in notice offers none', (
    tester,
  ) async {
    final lifecycle = _SignInLifecycle();
    final opened = await _pump(tester, lifecycle, _notice('required'));
    await tester.tap(find.text('Sign In'));
    await tester.pump();
    lifecycle.answer!.completeError(
      const AgentChatRequestException(
        code: 'providerUnavailable',
        message: 'The agent session has ended.',
      ),
    );
    await tester.pumpAndSettle();
    expect(opened, isEmpty);
    expect(find.textContaining('session has ended'), findsOneWidget);

    await _pump(tester, lifecycle, _notice('signedIn'));
    expect(find.text('Signed in to docs.'), findsOneWidget);
    expect(find.text('Sign In'), findsNothing);
    expect(find.text('Sign In Again'), findsNothing);
  });

  testWidgets('a runtime without the verb shows the notice alone', (
    tester,
  ) async {
    final lifecycle = _SignInLifecycle(supported: false);
    await _pump(tester, lifecycle, _notice('failed', error: 'denied'));

    expect(find.text('MCP server docs failed to start.'), findsOneWidget);
    expect(find.text('Sign In Again'), findsNothing);
  });
}
