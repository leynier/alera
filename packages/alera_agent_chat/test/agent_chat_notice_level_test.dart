import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

AgentChatItem _item(String type, Object? level) =>
    AgentChatItem.fromJson(<String, Object?>{
      'itemId': 'notice-1',
      'type': type,
      'status': 'completed',
      'createdAt': '2026-11-29T00:00:00Z',
      'updatedAt': '2026-11-29T00:00:00Z',
      'title': 'Model fallback',
      if (level != null) 'data': <String, Object?>{'level': level},
    });

void main() {
  test('a notice reads the level its agent gave it', () {
    expect(
      AgentChatNoticeLevel.fromItem(_item('notice', 'info')),
      AgentChatNoticeLevel.info,
    );
    expect(
      AgentChatNoticeLevel.fromItem(_item('notice', 'warning')),
      AgentChatNoticeLevel.warning,
    );
    expect(
      AgentChatNoticeLevel.fromItem(_item('notice', 'error')),
      AgentChatNoticeLevel.error,
    );
    expect(AgentChatNoticeLevel.fromItem(_item('notice', 'loud')), isNull);
    expect(AgentChatNoticeLevel.fromItem(_item('notice', null)), isNull);
    expect(AgentChatNoticeLevel.fromItem(_item('error', 'info')), isNull);
  });
}
