import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/forms/alera_provider_model_picker.dart';
import 'package:alera/src/design_system/layout/alera_sectioned_picker.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer_model_picker.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer_settings.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

const AgentChatComposerSettings _settings = AgentChatComposerSettings(
  provider: 'codex',
  providerInstanceId: 'codex',
  session: AgentChatSession(status: AgentChatSessionStatus.ready),
  providers: <AgentChatProviderInstance>[
    AgentChatProviderInstance(
      id: 'codex',
      provider: 'codex',
      label: 'Codex',
      models: <AgentChatModelOption>[
        AgentChatModelOption(id: 'a', label: 'Alpha'),
        AgentChatModelOption(id: 'b', label: 'Beta'),
      ],
    ),
  ],
  canSwitchProvider: true,
  configuring: false,
  preferences: AgentChatPreferences(
    favorites: <AgentChatSelection>[
      AgentChatSelection(providerInstanceId: 'codex', model: 'b'),
    ],
  ),
);

AleraPickerSection<String> _section(List<String> titles) =>
    AleraPickerSection<String>(
      title: 'Agent',
      rows: <AleraPickerRow<String>>[
        for (final title in titles)
          AleraPickerRow<String>(value: title, title: title),
      ],
    );

void main() {
  test('favorites lead the desktop sections and the filter keeps them', () {
    final rows = agentChatPickerSections(_settings).single.rows;
    expect(rows.map((row) => row.title).take(2), <String>['Beta', 'Alpha']);
    expect(rows.first.leading, isA<Icon>());
    final favorites = agentChatPickerSections(_settings, favoritesOnly: true);
    expect(favorites.single.rows.map((row) => row.title), <String>['Beta']);
  });

  testWidgets('the picker reports each opening and filters on demand', (
    tester,
  ) async {
    var opened = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: buildAleraDarkTheme(),
        home: Scaffold(
          body: Center(
            child: AleraProviderModelPicker<String>(
              label: 'Alpha',
              sections: <AleraPickerSection<String>>[
                _section(<String>['Beta', 'Alpha']),
              ],
              filterLabel: agentChatFavoritesOnlyLabel,
              filteredSections: <AleraPickerSection<String>>[
                _section(<String>['Beta']),
              ],
              onOpened: () => opened += 1,
              onSelected: (_) {},
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Alpha'));
    await tester.pumpAndSettle();
    expect(opened, 1);
    expect(find.text('Beta'), findsOneWidget);
    expect(find.text('Alpha'), findsNWidgets(2));

    await tester.tap(
      find.byKey(const ValueKey<String>('provider-model-picker-filter')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Beta'), findsOneWidget);
    expect(find.text('Alpha'), findsOneWidget);
    expect(opened, 1);
  });
}
