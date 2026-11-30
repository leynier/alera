import 'package:alera/src/features/agent_chat/presentation/agent_chat_timeline_announcer.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter_test/flutter_test.dart';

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

Map<String, Object?> _command(String id, {String status = 'completed'}) =>
    _item(
      id,
      'command_execution',
      status: status,
      normalized: <String, Object?>{'command': 'make $id'},
    );

AgentChatTimelineProjection _running(List<Map<String, Object?>> items) =>
    AgentChatTimelineProjection.build(
      AgentChatThread.fromSnapshot(
        AgentChatSnapshot.fromJson(<String, Object?>{
          'chatId': 'chat-1',
          'workspaceId': 'ws-1',
          'cursor': 1,
          'session': <String, Object?>{
            'status': 'running',
            'activeTurnId': 'turn-1',
          },
          'turns': <Object?>[
            <String, Object?>{'turnId': 'turn-1', 'status': 'running'},
          ],
          'items': <Object?>[_item('u1', 'user_message', text: 'Go'), ...items],
        }),
      ),
    );

List<String> _between(
  AgentChatTimelineProjection before,
  AgentChatTimelineProjection after,
  AgentChatScreenReaderAnnouncements level,
) => AgentChatTimelineAnnouncer.transitions(
  before: before,
  after: after,
  level: level,
);

void main() {
  final start = _running(<Map<String, Object?>>[_command('a')]);
  final narrated = _running(<Map<String, Object?>>[
    _command('a'),
    _item('m1', 'assistant_message', text: '## Plan\n- Fix **the** build'),
    _command('b', status: 'inProgress'),
  ]);

  test('status only reads no messages or steps', () {
    expect(
      _between(start, narrated, AgentChatScreenReaderAnnouncements.status),
      isEmpty,
    );
  });

  test('messages reads a finished message the agent worked after', () {
    expect(
      _between(start, narrated, AgentChatScreenReaderAnnouncements.messages),
      <String>['Agent: Plan Fix the build'],
    );
    // Read once.
    expect(
      _between(narrated, narrated, AgentChatScreenReaderAnnouncements.messages),
      isEmpty,
    );
  });

  test('a reply still being written is not read', () {
    final streaming = _running(<Map<String, Object?>>[
      _command('a'),
      _item('m1', 'assistant_message', text: 'Part', status: 'inProgress'),
    ]);
    expect(
      _between(start, streaming, AgentChatScreenReaderAnnouncements.messages),
      isEmpty,
    );
  });

  test('everything also reads the step the agent moved to', () {
    expect(
      _between(start, narrated, AgentChatScreenReaderAnnouncements.everything),
      <String>['Agent: Plan Fix the build', 'Running make b'],
    );
  });

  test('the first projection of a turn is a silent baseline', () {
    final empty = AgentChatTimelineProjection.build(
      AgentChatThread.fromSnapshot(
        AgentChatSnapshot.fromJson(<String, Object?>{
          'chatId': 'chat-1',
          'workspaceId': 'ws-1',
          'cursor': 1,
        }),
      ),
    );
    expect(
      _between(empty, narrated, AgentChatScreenReaderAnnouncements.everything),
      isEmpty,
    );
  });
}
