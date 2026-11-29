import 'dart:async';

import 'package:alera/src/design_system/markdown/alera_markdown_table_text.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';

/// Screen reader announcements for what changes without the reader moving:
/// a new request, a turn that settles, a message that failed to send. Each
/// is announced once, on the transition between two projections, so a
/// remounted timeline never repeats an old one. With [level] above status,
/// a running turn also reads each message the agent finished and went on
/// working after, and with everything the step it is on.
abstract final class AgentChatTimelineAnnouncer {
  // Nobody listens to a longer message through an announcement.
  static const int _messageMaxLength = 2000;

  static void announce(
    BuildContext context, {
    required AgentChatTimelineProjection before,
    required AgentChatTimelineProjection after,
    AgentChatScreenReaderAnnouncements level =
        AgentChatScreenReaderAnnouncements.status,
  }) {
    final messages = transitions(before: before, after: after, level: level);
    if (messages.isEmpty) return;
    final view = View.maybeOf(context);
    if (view == null) return;
    final direction = Directionality.maybeOf(context) ?? TextDirection.ltr;
    for (final message in messages) {
      unawaited(SemanticsService.sendAnnouncement(view, message, direction));
    }
  }

  /// The announcements between [before] and [after], oldest event first.
  static List<String> transitions({
    required AgentChatTimelineProjection before,
    required AgentChatTimelineProjection after,
    AgentChatScreenReaderAnnouncements level =
        AgentChatScreenReaderAnnouncements.status,
  }) {
    final messages = <String>[];
    final pending = <String>{for (final request in before.requests) request.id};
    for (final request in after.requests) {
      if (pending.contains(request.id)) continue;
      final title = agentChatRequestTitle(request).trim();
      final sentence = RegExp(r'[.?!]$').hasMatch(title) ? title : '$title.';
      messages.add('$sentence The agent is waiting for your decision.');
    }
    for (final entry in after.entries) {
      switch (entry) {
        case AgentChatTurnEntry(:final section)
            when section.working &&
                level != AgentChatScreenReaderAnnouncements.status:
          final previous = before.sectionFor(section.turnId);
          // The first projection of a turn is a silent baseline.
          if (previous == null) continue;
          messages.addAll(
            _turnDetail(
              previous,
              section,
              steps: level == AgentChatScreenReaderAnnouncements.everything,
            ),
          );
        case AgentChatTurnEntry(:final section) when !section.working:
          final previous = before.sectionFor(section.turnId);
          if (previous == null || !previous.working) continue;
          messages.add(_settled(section.outcome));
        case AgentChatOutgoingEntry(:final message)
            when message.status == AgentChatOutgoingStatus.failed:
          final index = before.indexOfKey(entry.key);
          final previous = index == null ? null : before.entries[index];
          if (previous case AgentChatOutgoingEntry(message: final old)
              when old.status == AgentChatOutgoingStatus.failed) {
            continue;
          }
          messages.add('The message was not sent.');
        default:
          break;
      }
    }
    return messages;
  }

  /// The messages of [after] the agent finished and went on working after
  /// since [before], then the step it moved on to when [steps] is on. The
  /// closing reply is left for the reader; reasoning is never read.
  static List<String> _turnDetail(
    AgentChatTurnSection before,
    AgentChatTurnSection after, {
    required bool steps,
  }) {
    final read = <String>{
      for (final item in _narration(before))
        if (!item.isInProgress) item.id,
    };
    final messages = <String>[
      for (final item in _narration(after))
        if (!item.isInProgress && !read.contains(item.id))
          if (_spoken(item.text) case final text when text.isNotEmpty)
            'Agent: $text',
    ];
    final step = after.liveWork?.label;
    if (steps && step != null && step != before.liveWork?.label) {
      messages.add(step);
    }
    return messages;
  }

  /// Messages the agent wrote and then kept working after, oldest first.
  static Iterable<AgentChatItem> _narration(AgentChatTurnSection section) =>
      <AgentChatItem>[
        for (final segment in section.segments)
          for (final row in segment.activity)
            if (row case AgentChatItemRow(:final item)
                when item.type == AgentChatItemType.assistantMessage)
              item,
      ];

  static String _spoken(String markdown) {
    final cut = markdown.length > _messageMaxLength;
    final plain =
        aleraMarkdownPlainText(
              cut ? markdown.substring(0, _messageMaxLength) : markdown,
            )
            .replaceAll(RegExp(r'^\s*```.*$', multiLine: true), '')
            .replaceAll(
              RegExp(r'^\s{0,3}(?:#{1,6}|>|[-*+]|\d+[.)])\s+', multiLine: true),
              '',
            )
            .replaceAll(RegExp(r'\s+'), ' ')
            .trim();
    return cut && plain.isNotEmpty ? '$plain More in the chat.' : plain;
  }

  static String _settled(AgentChatTurnOutcome outcome) => switch (outcome) {
    AgentChatTurnOutcome.succeeded ||
    AgentChatTurnOutcome.running => 'The agent finished.',
    AgentChatTurnOutcome.failed => 'The turn failed.',
    AgentChatTurnOutcome.cancelled => 'The turn was cancelled.',
    AgentChatTurnOutcome.stopped => 'The turn stopped.',
    AgentChatTurnOutcome.interruptedByRestart =>
      'The turn was interrupted when the runtime restarted.',
  };
}
