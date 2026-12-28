import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer_controls.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/question_subject_host.dart';

/// Claude Code reports each model's levels and names no default level.
const List<AgentChatProviderInstance> _providers = <AgentChatProviderInstance>[
  AgentChatProviderInstance(
    id: 'claudeAgent',
    provider: 'claudeAgent',
    label: 'Claude',
    models: <AgentChatModelOption>[
      AgentChatModelOption(
        id: 'claude-fable-5-2',
        label: 'Fable 5.2',
        reasoningEfforts: <String>['low', 'high', 'max'],
      ),
      AgentChatModelOption(id: 'claude-haiku-5-5', label: 'Haiku 5.5'),
      AgentChatModelOption(id: null, label: 'Provider Default'),
    ],
  ),
];

AgentChatComposerSettings _settings(String? model, {String? effort}) =>
    AgentChatComposerSettings(
      provider: 'claudeAgent',
      providerInstanceId: 'claudeAgent',
      session: AgentChatSession(
        status: AgentChatSessionStatus.ready,
        model: model,
        reasoningEffort: effort,
      ),
      providers: _providers,
      canSwitchProvider: true,
      configuring: false,
    );

Future<List<AgentChatConfiguration>> _pump(
  WidgetTester tester,
  AgentChatComposerSettings settings,
) async {
  final configured = <AgentChatConfiguration>[];
  await tester.pumpWidget(
    MaterialApp(
      theme: buildAleraDarkTheme(),
      home: Scaffold(
        body: Align(
          alignment: Alignment.bottomLeft,
          child: QuestionSubjectHost(
            child: AgentChatComposerControls(
              settings: settings,
              enabled: true,
              busy: false,
              compact: false,
              onChoose: (_, _) {},
              onConfigure: configured.add,
              onRetryCatalog: () {},
              onOpenProviderSettings: () {},
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pump();
  return configured;
}

final Finder _chip = find.byKey(
  const ValueKey<String>('agent-chat-effort-chip'),
);

void main() {
  testWidgets('the effort picker offers only the selected model levels', (
    tester,
  ) async {
    final configured = await _pump(tester, _settings('claude-fable-5-2'));
    expect(find.descendant(of: _chip, matching: find.text('Effort')), findsOne);
    await tester.tap(_chip);
    await tester.pumpAndSettle();
    expect(find.text('Default'), findsOneWidget);
    expect(find.text('Low'), findsOneWidget);
    expect(find.text('Max'), findsOneWidget);
    expect(find.text('Medium'), findsNothing);
    await tester.tap(find.text('Max'));
    await tester.pumpAndSettle();
    expect(configured.single.reasoningEffort, 'max');
  });

  testWidgets('Default clears a chosen effort', (tester) async {
    final configured = await _pump(
      tester,
      _settings('claude-fable-5-2', effort: 'high'),
    );
    await tester.tap(_chip);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Default'));
    await tester.pumpAndSettle();
    expect(configured.single.resetReasoningEffort, isTrue);
  });

  testWidgets('a model without levels and the provider default hide it', (
    tester,
  ) async {
    await _pump(tester, _settings('claude-haiku-5-5'));
    expect(_chip, findsNothing);
    await _pump(tester, _settings(null));
    expect(_chip, findsNothing);
  });

  test('a model switch keeps an effort the next model offers', () {
    final fable = _providers.single.modelById('claude-fable-5-2')!;
    final haiku = _providers.single.modelById('claude-haiku-5-5')!;
    expect(fable.carriedReasoningEffort('max'), 'max');
    expect(fable.carriedReasoningEffort('medium'), isNull);
    expect(haiku.carriedReasoningEffort('max'), isNull);
    expect(fable.carriedReasoningEffort(null), isNull);
  });
}
