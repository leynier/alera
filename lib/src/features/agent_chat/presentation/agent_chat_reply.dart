import 'package:alera/src/design_system/chat/alera_composer_banner.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_table_text.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/widgets.dart';

// Long enough to recognize the response, short enough not to resend it.
const int _openingMaxLength = 160;

/// The agent response the next message replies to, set from a response's
/// Reply action and cleared once the message goes out or the person
/// cancels it.
class AgentChatReply extends ValueNotifier<AgentChatItem?> {
  AgentChatReply() : super(null);

  /// Holds [response] and puts the caret in [focus], the composer.
  void replyTo(AgentChatItem response, {FocusNode? focus}) {
    value = response;
    focus?.requestFocus();
  }

  void cancel() => value = null;
}

/// How [response] starts, as one plain line clamped for a quote.
String agentChatReplyOpening(String response) {
  final plain = aleraMarkdownPlainText(response)
      .replaceAll(RegExp(r'^\s*```.*$', multiLine: true), '')
      .replaceAll(
        RegExp(r'^\s{0,3}(?:#{1,6}|>|[-*+]|\d+[.)])\s+', multiLine: true),
        '',
      )
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  return plain.length <= _openingMaxLength
      ? plain
      : '${plain.substring(0, _openingMaxLength).trimRight()}…';
}

/// [text] led by a quote of the response it replies to. The agent gets the
/// response's opening and its item id, not the whole text, which is already
/// in its conversation.
String agentChatReplyMessage(AgentChatItem response, String text) {
  final opening = agentChatReplyOpening(response.text);
  final quote = <String>[
    '> Replying to your earlier message (item ${response.id}):',
    if (opening.isNotEmpty) '> $opening',
  ].join('\n');
  return text.trim().isEmpty ? quote : '$quote\n\n$text';
}

/// The composer's header while [reply] holds a response, else `null`.
Widget? agentChatReplyBanner(AgentChatReply? reply) {
  final response = reply?.value;
  if (reply == null || response == null) return null;
  return AleraComposerBanner(
    key: const ValueKey<String>('agent-chat-reply-banner'),
    title: 'Replying to Response',
    icon: AleraIcons.comment,
    detail: agentChatReplyOpening(response.text),
    cancelShortcutLabel: 'Esc',
    onCancel: reply.cancel,
  );
}
