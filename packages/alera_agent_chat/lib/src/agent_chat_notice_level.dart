import 'package:alera_agent_chat/src/agent_chat_item.dart';

/// How strongly a notice asks for attention, as its agent marked it in
/// `data.level` (T3 Code f22d01bf77). Notices without one keep the look
/// their surface gives every notice.
enum AgentChatNoticeLevel {
  info,
  warning,
  error;

  static AgentChatNoticeLevel? fromItem(AgentChatItem item) {
    if (item.type != AgentChatItemType.notice) return null;
    return switch (item.data['level']) {
      'info' => AgentChatNoticeLevel.info,
      'warning' => AgentChatNoticeLevel.warning,
      'error' => AgentChatNoticeLevel.error,
      _ => null,
    };
  }
}
