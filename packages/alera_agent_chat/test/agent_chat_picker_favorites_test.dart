import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

const List<AgentChatProviderInstance> _providers = <AgentChatProviderInstance>[
  AgentChatProviderInstance(
    id: 'codex',
    provider: 'codex',
    label: 'Codex',
    models: <AgentChatModelOption>[
      AgentChatModelOption(id: 'a', label: 'Model Alpha'),
      AgentChatModelOption(id: 'b', label: 'Model Beta'),
      AgentChatModelOption(id: 'c', label: 'Model Gamma'),
    ],
  ),
  AgentChatProviderInstance(
    id: 'claude',
    provider: 'claude',
    label: 'Claude',
    models: <AgentChatModelOption>[
      AgentChatModelOption(id: 'opus', label: 'Opus'),
    ],
  ),
];

const AgentChatPreferences _preferences = AgentChatPreferences(
  favorites: <AgentChatSelection>[
    AgentChatSelection(providerInstanceId: 'codex', model: 'c'),
    AgentChatSelection(
      providerInstanceId: 'codex',
      model: 'b',
      interactionMode: AgentChatInteractionMode.plan,
    ),
  ],
  models: <String, AgentChatModelPreferences>{
    'codex': AgentChatModelPreferences(order: <String>['a', 'b', 'c']),
  },
);

void main() {
  test('favorites lead their section in the configured order', () {
    final groups = agentChatPickerGroups(
      providers: _providers,
      preferences: _preferences,
    );
    final codex = groups.first.rows;
    expect(codex.map((row) => row.model.id), <String?>['b', 'c', 'a', null]);
    expect(codex.map((row) => row.favorite), <bool>[true, true, false, false]);
    expect(groups.last.rows.every((row) => !row.favorite), isTrue);
  });

  test('favorites only keeps just the favorites, with the search', () {
    final groups = agentChatPickerGroups(
      providers: _providers,
      preferences: _preferences,
      favoritesOnly: true,
    );
    expect(groups, hasLength(1));
    expect(groups.single.rows.map((row) => row.model.id), <String?>['b', 'c']);
    expect(
      agentChatPickerGroups(
        providers: _providers,
        preferences: _preferences,
        favoritesOnly: true,
        query: 'gamma',
      ).single.rows.single.model.id,
      'c',
    );
    expect(
      agentChatPickerGroups(providers: _providers, favoritesOnly: true),
      isEmpty,
    );
  });

  test('the catalog refresh runs at most once per interval per key', () {
    var now = DateTime(2026, 11, 28, 10);
    final throttle = AgentChatCatalogRefreshThrottle(clock: () => now);
    expect(throttle.claim('host/ws'), isTrue);
    expect(throttle.claim('host/ws'), isFalse);
    expect(throttle.claim('host/other'), isTrue);
    now = now.add(const Duration(minutes: 4));
    expect(throttle.claim('host/ws'), isFalse);
    now = now.add(const Duration(minutes: 1));
    expect(throttle.claim('host/ws'), isTrue);
    throttle.release('host/ws');
    expect(throttle.claim('host/ws'), isTrue);
  });
}
