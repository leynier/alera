import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_item_details.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('expanded tool output is readable by screen readers', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      MaterialApp(
        theme: buildAleraDarkTheme(),
        home: Scaffold(
          body: AgentChatItemDetails(
            item: AgentChatItem.fromJson(<String, Object?>{
              'itemId': 'c1',
              'turnId': 'turn-1',
              'type': 'command_execution',
              'status': 'completed',
              'createdAt': '2026-10-12T10:00:00Z',
              'updatedAt': '2026-10-12T10:00:00Z',
              'output': 'All 12 tests passed',
              'normalized': <String, Object?>{'command': 'make test'},
            }),
            onOpenFile: (_) {},
          ),
        ),
      ),
    );
    expect(find.bySemanticsLabel('make test'), findsOneWidget);
    expect(find.bySemanticsLabel('All 12 tests passed'), findsOneWidget);
    semantics.dispose();
  });
}
