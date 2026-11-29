import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/design_system/layout/alera_section_header.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_settings_sheet.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// Claude Code reports each model's levels and names no default level.
const AgentChatModelOption _fable = AgentChatModelOption(
  id: 'claude-fable-5-2',
  label: 'Fable 5.2',
  reasoningEfforts: <String>['low', 'high', 'max'],
);

Future<List<AgentChatConfiguration>> _pump(
  WidgetTester tester, {
  required AgentChatModelOption model,
  String? effort,
}) async {
  final configured = <AgentChatConfiguration>[];
  await tester.pumpWidget(
    MaterialApp(
      theme: buildAleraMobileDarkTheme(),
      home: Scaffold(
        body: AgentChatSettingsPanel(
          current: AgentChatSettingsCurrent(
            runtimeMode: AgentChatRuntimeMode.approvalRequired,
            interactionMode: AgentChatInteractionMode.standard,
            model: model,
            reasoningEffort: effort,
            effortSupported: true,
          ),
          onConfigure: (configuration) async => configured.add(configuration),
        ),
      ),
    ),
  );
  await tester.pump();
  return configured;
}

void main() {
  testWidgets('a Claude model lists its own levels and Default', (
    tester,
  ) async {
    final configured = await _pump(tester, model: _fable, effort: 'high');
    expect(find.byType(AleraSectionHeader), findsOneWidget);
    expect(find.text('Low'), findsOneWidget);
    expect(find.text('Max'), findsOneWidget);
    expect(find.text('Medium'), findsNothing);
    await tester.tap(find.byKey(const Key('agent-chat-effort-default')));
    await tester.pump();
    expect(configured.single.resetReasoningEffort, isTrue);
  });

  testWidgets('a model without levels shows no effort section', (tester) async {
    await _pump(
      tester,
      model: const AgentChatModelOption(id: 'claude-haiku-5-5', label: 'Haiku'),
    );
    expect(find.byType(AleraSectionHeader), findsNothing);
    expect(find.byKey(const Key('agent-chat-effort-default')), findsNothing);
  });

  testWidgets('a model with a default level offers no separate Default', (
    tester,
  ) async {
    await _pump(
      tester,
      model: const AgentChatModelOption(
        id: 'gpt-6',
        label: 'GPT 6',
        reasoningEfforts: <String>['low', 'high'],
        defaultReasoningEffort: 'high',
      ),
    );
    expect(find.text('Model default'), findsOneWidget);
    expect(find.byKey(const Key('agent-chat-effort-default')), findsNothing);
  });
}
