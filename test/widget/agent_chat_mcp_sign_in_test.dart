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
  _SignInLifecycle({this.supported = true, this.pastes = false});

  final bool supported;
  final bool pastes;
  final List<(String, String)> starts = <(String, String)>[];
  final List<String> callbacks = <String>[];
  Completer<AgentChatMcpSignInStart>? answer;
  Completer<void>? finished;

  @override
  Future<bool> supports(String capability) async =>
      supported &&
      (capability == AgentChatWire.mcpSignInCapability ||
          (pastes && capability == AgentChatWire.mcpSignInCompleteCapability));

  @override
  Future<void> completeMcpSignIn(
    AgentChatRef chat, {
    required String requestId,
    required String server,
    required String callbackUrl,
  }) {
    callbacks.add(callbackUrl);
    return (finished = Completer<void>()).future;
  }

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

  group('pasting the address back', () {
    const callback = 'http://127.0.0.1:4567/callback?code=c&state=s';
    final field = find.byKey(
      const ValueKey<String>('agent-chat-mcp-sign-in-callback-notice-1'),
    );
    final finish = find.byKey(
      const ValueKey<String>('agent-chat-mcp-sign-in-finish-notice-1'),
    );

    Future<_SignInLifecycle> started(WidgetTester tester) async {
      final lifecycle = _SignInLifecycle(pastes: true);
      await _pump(tester, lifecycle, _notice('required'));
      await tester.tap(find.text('Sign In'));
      await tester.pump();
      lifecycle.answer!.complete(
        AgentChatMcpSignInStart(authorizationUrl: Uri.parse(_authorize)),
      );
      await tester.pumpAndSettle();
      return lifecycle;
    }

    testWidgets('the address the browser opened finishes the sign-in', (
      tester,
    ) async {
      final lifecycle = await started(tester);
      expect(field, findsOneWidget);
      expect(find.textContaining("copy that page's address"), findsOneWidget);
      expect(tester.widget<FilledButton>(finish).onPressed, isNull);

      await tester.enterText(field, '  $callback ');
      await tester.pump();
      await tester.tap(finish);
      await tester.pump();
      expect(lifecycle.callbacks, <String>[callback]);
      expect(find.textContaining('Finishing the sign-in'), findsOneWidget);
      lifecycle.finished!.complete();
      await tester.pumpAndSettle();

      expect(field, findsNothing);
      expect(find.textContaining('Finishing the sign-in'), findsNothing);
    });

    testWidgets('a wrong address says why and keeps the field', (tester) async {
      final lifecycle = await started(tester);
      await tester.enterText(field, 'http://elsewhere.example/');
      await tester.pump();
      await tester.tap(finish);
      await tester.pump();
      lifecycle.finished!.completeError(
        const AgentChatRequestException(
          code: 'mcpSignInWrongAddress',
          message: "That isn't the address from this sign-in.",
        ),
      );
      await tester.pumpAndSettle();

      expect(find.textContaining("isn't the address"), findsOneWidget);
      expect(field, findsOneWidget);
    });

    testWidgets('an expired sign-in asks to start again', (tester) async {
      final lifecycle = await started(tester);
      await tester.enterText(field, callback);
      await tester.pump();
      await tester.tap(finish);
      await tester.pump();
      lifecycle.finished!.completeError(
        const AgentChatRequestException(
          code: 'mcpSignInExpired',
          message: 'This sign-in to docs has ended. Start it again.',
        ),
      );
      await tester.pumpAndSettle();

      expect(find.textContaining('has ended'), findsOneWidget);
      expect(field, findsNothing);
      expect(find.text('Sign In'), findsOneWidget);
    });

    testWidgets('a sign-in finished elsewhere drops the field', (tester) async {
      final lifecycle = await started(tester);
      await _pump(tester, lifecycle, _notice('pending'));
      expect(field, findsOneWidget);

      await _pump(tester, lifecycle, _notice('signedIn'));

      expect(field, findsNothing);
      expect(find.text('Signed in to docs.'), findsOneWidget);
    });
  });
}
