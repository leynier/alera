import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_usage_popover.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a usage limit shows its pace and a tick for the time gone by', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: buildAleraDarkTheme(),
        home: Scaffold(
          body: AgentChatUsageDetails(
            now: DateTime.utc(2026, 11, 28, 12),
            usage: AgentChatUsage.fromJson(<String, Object?>{
              'windows': <Object?>[
                <String, Object?>{
                  'id': 'five_hour',
                  'kind': 'session',
                  'label': 'Session',
                  'usedPercent': 60,
                  'resetsAt': '2026-11-28T15:00:00Z',
                  'windowDurationMins': 300,
                },
              ],
            }),
          ),
        ),
      ),
    );
    expect(find.text('Ahead of pace · 60% of the window left'), findsOneWidget);
    expect(
      find.byKey(const ValueKey<String>('agent-chat-usage-pace-tick')),
      findsOneWidget,
    );
  });
}
