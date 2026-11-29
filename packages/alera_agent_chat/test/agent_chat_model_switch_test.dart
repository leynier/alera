import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

Map<String, Object?> _prompt(String turnId) => <String, Object?>{
  'itemId': 'prompt-$turnId',
  'turnId': turnId,
  'type': 'user_message',
  'status': 'completed',
  'createdAt': '2026-11-20T10:00:00Z',
  'updatedAt': '2026-11-20T10:00:00Z',
  'text': 'Go',
};

Map<String, Object?> _turn(
  String id, {
  String provider = 'codex',
  String? model,
  String? effort,
  String status = 'completed',
}) => <String, Object?>{
  'turnId': id,
  'status': status,
  'startedAt': '2026-11-20T10:00:00Z',
  'provider': provider,
  'providerInstanceId': provider,
  'model': ?model,
  'reasoningEffort': ?effort,
};

AgentChatThread _thread(
  List<Map<String, Object?>> turns, {
  Map<String, Object?> session = const <String, Object?>{'status': 'ready'},
  List<Map<String, Object?>> extraItems = const <Map<String, Object?>>[],
}) => AgentChatThread.fromSnapshot(
  AgentChatSnapshot.fromJson(<String, Object?>{
    'chatId': 'chat-1',
    'workspaceId': 'ws-1',
    'cursor': 1,
    'session': session,
    'turns': turns,
    'items': <Map<String, Object?>>[
      for (final turn in turns) _prompt(turn['turnId']! as String),
      ...extraItems,
    ],
  }),
);

List<AgentChatTurnSection> _sections(AgentChatThread thread) =>
    <AgentChatTurnSection>[
      for (final entry in AgentChatTimelineProjection.build(
        thread,
      ).entries.whereType<AgentChatTurnEntry>())
        entry.section,
    ];

void main() {
  test('a model or effort change on the same provider marks the turn', () {
    final sections = _sections(
      _thread(<Map<String, Object?>>[
        _turn('t1', model: 'gpt-5', effort: 'low'),
        _turn('t2', model: 'gpt-5', effort: 'low'),
        _turn('t3', model: 'gpt-5-mini', effort: 'high'),
        _turn('t4', model: 'gpt-5-mini', effort: 'medium'),
      ]),
    );
    expect(sections[0].modelSwitch, isNull);
    expect(sections[1].modelSwitch, isNull);
    final both = sections[2].modelSwitch!;
    expect(agentChatModelSwitchLabel(both), 'Model and Effort Changed');
    expect(both.fromLabel, 'gpt-5 Low Effort');
    expect(both.toLabel, 'gpt-5-mini High Effort');
    final effort = sections[3].modelSwitch!;
    expect(agentChatModelSwitchLabel(effort), 'Effort Changed');
    expect(effort.toLabel, 'Medium Effort');
  });

  test('a provider change or an unrecorded side is not a switch', () {
    final sections = _sections(
      _thread(<Map<String, Object?>>[
        _turn('t1', model: 'gpt-5'),
        _turn('t2', provider: 'claudeAgent', model: 'opus'),
        _turn('t3', provider: 'claudeAgent', model: 'opus', effort: 'high'),
      ]),
    );
    expect(sections[1].modelSwitch, isNull);
    expect(sections[2].modelSwitch, isNull);
  });

  test('a starting turn shows its startup step until its first output', () {
    final starting = _sections(
      _thread(
        <Map<String, Object?>>[_turn('t1', status: 'running')],
        session: <String, Object?>{
          'status': 'running',
          'activeTurnId': 't1',
          'startupPhase': 'mcp',
        },
      ),
    ).single;
    final now = DateTime.utc(2026, 11, 20, 10, 1);
    expect(
      agentChatTurnHeaderLabel(starting, now: now),
      'Starting MCP servers',
    );

    final answered = _sections(
      _thread(
        <Map<String, Object?>>[_turn('t1', status: 'running')],
        session: <String, Object?>{
          'status': 'running',
          'activeTurnId': 't1',
          'startupPhase': 'mcp',
        },
        extraItems: <Map<String, Object?>>[
          <String, Object?>{
            'itemId': 'answer',
            'turnId': 't1',
            'type': 'assistant_message',
            'status': 'inProgress',
            'createdAt': '2026-11-20T10:00:01Z',
            'updatedAt': '2026-11-20T10:00:01Z',
            'text': 'Looking',
          },
        ],
      ),
    ).single;
    expect(agentChatTurnHeaderLabel(answered, now: now), 'Working for 1m 0s');
  });

  test(
    'an older runtime without a phase reads Starting only while starting',
    () {
      final session = AgentChatSession.fromJson(<String, Object?>{
        'status': 'starting',
      });
      expect(agentChatStartupLabel(session), 'Starting');
      expect(
        agentChatStartupLabel(
          AgentChatSession.fromJson(<String, Object?>{'status': 'running'}),
        ),
        isNull,
      );
      expect(agentChatStartupPhaseLabel('somethingNew'), 'Starting');
    },
  );
}
