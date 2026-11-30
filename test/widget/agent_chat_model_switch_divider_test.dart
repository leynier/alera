import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_timeline_context.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_turn_view.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> _prompt(String turnId, {String status = 'completed'}) =>
    <String, Object?>{
      'itemId': 'prompt-$turnId',
      'turnId': turnId,
      'type': 'user_message',
      'status': status,
      'createdAt': '2026-10-12T10:00:00Z',
      'updatedAt': '2026-10-12T10:00:00Z',
      'text': 'Go on',
    };

Map<String, Object?> _turn(
  String id,
  String model,
  String effort, {
  String status = 'completed',
}) => <String, Object?>{
  'turnId': id,
  'status': status,
  'startedAt': '2026-10-12T10:00:00Z',
  'provider': 'codex',
  'providerInstanceId': 'codex',
  'model': model,
  'reasoningEffort': effort,
};

/// The second of two turns: the first on gpt-5 low, the second on
/// gpt-5-mini high, still running while the provider reports `mcp`.
AgentChatTurnSection _switchedSection() => AgentChatTimelineProjection.build(
  AgentChatThread.fromSnapshot(
    AgentChatSnapshot.fromJson(<String, Object?>{
      'chatId': 'chat-1',
      'workspaceId': 'ws-1',
      'cursor': 1,
      'session': <String, Object?>{
        'status': 'running',
        'activeTurnId': 't2',
        'startupPhase': 'mcp',
      },
      'turns': <Object?>[
        _turn('t1', 'gpt-5', 'low'),
        _turn('t2', 'gpt-5-mini', 'high', status: 'running'),
      ],
      'items': <Object?>[_prompt('t1'), _prompt('t2')],
    }),
  ),
).entries.whereType<AgentChatTurnEntry>().last.section;

void _ignore(String _) {}

void _noop() {}

void main() {
  testWidgets('a turn on another model shows the switch and its startup step', (
    tester,
  ) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          agentChatClockProvider.overrideWithValue(
            () => DateTime.utc(2026, 10, 12, 10, 0, 7),
          ),
        ],
        child: MaterialApp(
          theme: buildAleraDarkTheme(),
          home: Scaffold(
            body: SingleChildScrollView(
              child: AgentChatTurnView(
                section: _switchedSection(),
                actions: const AgentChatTimelineActions(
                  chatId: 'chat-1',
                  onRetrySend: _ignore,
                  onEditSend: _ignore,
                  onOpenLink: _ignore,
                  onOpenFile: _ignore,
                  onImplementPlan: _noop,
                ),
                expansion: AgentChatExpansion(),
                workspacePath: '/work',
              ),
            ),
          ),
        ),
      ),
    );
    expect(find.text('Model and Effort Changed'), findsOneWidget);
    expect(find.text('gpt-5 Low Effort'), findsOneWidget);
    expect(find.text('gpt-5-mini High Effort'), findsOneWidget);
    expect(find.text('Starting MCP servers'), findsOneWidget);
  });
}
