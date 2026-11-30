import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

Map<String, Object?> _item(
  String id,
  String type, {
  String status = 'completed',
  String text = '',
  Map<String, Object?> normalized = const <String, Object?>{},
}) => <String, Object?>{
  'itemId': id,
  'turnId': 'turn-1',
  'type': type,
  'status': status,
  'createdAt': '2026-10-12T10:00:00Z',
  'updatedAt': '2026-10-12T10:00:00Z',
  'text': text,
  'normalized': normalized,
};

Map<String, Object?> _task(
  String id, {
  String status = 'completed',
  String subagent = 'running',
}) => _item(
  id,
  'dynamic_tool_call',
  status: status,
  normalized: <String, Object?>{
    'toolName': 'Task',
    'subagent': <String, Object?>{'status': subagent, 'description': id},
  },
);

Map<String, Object?> _command(String id) => _item(
  id,
  'command_execution',
  normalized: <String, Object?>{'command': 'make'},
);

AgentChatTurnSegment _segment(List<Map<String, Object?>> items) {
  final thread = AgentChatThread.fromSnapshot(
    AgentChatSnapshot.fromJson(<String, Object?>{
      'chatId': 'chat-1',
      'workspaceId': 'ws-1',
      'cursor': 1,
      'session': <String, Object?>{
        'status': 'running',
        'activeTurnId': 'turn-1',
      },
      'turns': <Object?>[
        <String, Object?>{
          'turnId': 'turn-1',
          'status': 'running',
          'startedAt': '2026-10-12T10:00:00Z',
        },
      ],
      'items': <Map<String, Object?>>[
        _item('u1', 'user_message', text: 'Go'),
        ...items,
      ],
    }),
  );
  return AgentChatTimelineProjection.build(thread).entries
      .whereType<AgentChatTurnEntry>()
      .single
      .section
      .segments
      .last;
}

void main() {
  group('waiting on sub-agents', () {
    test('running sub-agents at the tail replace Thinking', () {
      final live = _segment(<Map<String, Object?>>[
        _command('c1'),
        _task('t1'),
        _task('t2'),
      ]).liveWork!;
      expect(live.waitingOnSubagents, 2);
      expect(live.label, 'Waiting on 2 sub-agents');
    });

    test('a finished reply parked on a sub-agent still waits', () {
      final segment = _segment(<Map<String, Object?>>[
        _task('t1'),
        _item('a1', 'assistant_message', text: 'Started the agent.'),
      ]);
      expect(segment.liveWork!.label, 'Waiting on a sub-agent');
      expect(segment.replyStreaming, isFalse);
    });

    test('one sub-agent still starting keeps its own label', () {
      final live = _segment(<Map<String, Object?>>[
        _task('t1', status: 'inProgress'),
      ]).liveWork!;
      expect(live.waitingOnSubagents, 1);
      expect(live.label, 'Running sub-agent: t1');
    });

    test('work after the sub-agents is not waiting', () {
      final live = _segment(<Map<String, Object?>>[_task('t1'), _command('c1')])
          .liveWork!;
      expect(live.waitingOnSubagents, 0);
      expect(live.label, isNot(contains('Waiting')));
    });

    test('finished sub-agents are not waited on', () {
      final live = _segment(<Map<String, Object?>>[
        _task('t1', subagent: 'completed'),
      ]).liveWork!;
      expect(live.waitingOnSubagents, 0);
    });
  });

  test('a reply being written marks the segment as streaming', () {
    final segment = _segment(<Map<String, Object?>>[
      _command('c1'),
      _item('a1', 'assistant_message', text: 'Part', status: 'inProgress'),
    ]);
    expect(segment.replyStreaming, isTrue);
    expect(segment.liveWork, isNotNull);
  });
}
