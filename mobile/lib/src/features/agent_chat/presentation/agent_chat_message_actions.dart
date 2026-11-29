import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_history_actions.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:share_plus/share_plus.dart';

enum _HistoryAction { fork, rewind }

/// When a message was sent: the time alone today, the date before it on an
/// older message, and the year too when it is not this year. The clock
/// follows the phone's 24-hour setting.
String agentChatMessageTimeLabel(
  BuildContext context,
  DateTime time, {
  DateTime? now,
}) {
  final local = time.toLocal();
  final today = (now ?? DateTime.now()).toLocal();
  final localizations = MaterialLocalizations.of(context);
  final clock = localizations.formatTimeOfDay(
    TimeOfDay.fromDateTime(local),
    alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
  );
  if (local.year == today.year &&
      local.month == today.month &&
      local.day == today.day) {
    return clock;
  }
  final date = local.year == today.year
      ? localizations.formatShortMonthDay(local)
      : localizations.formatShortDate(local);
  return '$date, $clock';
}

/// Copy, Share and the time under a message, plus Fork From Here under an
/// answer and Rewind To Here under a prompt where the chat supports them.
class const AgentChatMessageActions({
  super.key,
  required final String text,
  final DateTime? time,
  final String? forkTurnId,
  final String? rewindTurnId,
  final bool shareable = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final stamp = time;
    final history = AgentChatHistoryActions.maybeOf(context);
    final fork = forkTurnId == null ? null : history?.onFork;
    final rewind = rewindTurnId == null ? null : history?.onRewind;
    return Row(
      mainAxisSize: .min,
      children: <Widget>[
        IconButton(
          tooltip: 'Copy Message',
          visualDensity: .compact,
          onPressed: () => unawaited(_copy(context)),
          icon: const Icon(AleraIcons.copy, size: AleraTokens.space16),
        ),
        if (shareable)
          Builder(
            builder: (context) => IconButton(
              tooltip: 'Share Reply',
              visualDensity: .compact,
              onPressed: () => unawaited(_share(context)),
              icon: const Icon(AleraIcons.share, size: AleraTokens.space16),
            ),
          ),
        if (stamp != null && stamp.millisecondsSinceEpoch > 0)
          Text(
            agentChatMessageTimeLabel(context, stamp),
            style: Theme.of(context).textTheme.labelSmall
                ?.copyWith(color: AleraTokens.foregroundFaint),
          ),
        if (fork != null || rewind != null)
          PopupMenuButton<_HistoryAction>(
            tooltip: 'Message Actions',
            icon: const Icon(AleraIcons.more, size: AleraTokens.space16),
            onSelected: (action) {
              if (action == _HistoryAction.fork) {
                fork?.call(forkTurnId!);
              } else {
                rewind?.call(rewindTurnId!);
              }
            },
            itemBuilder: (context) => <PopupMenuEntry<_HistoryAction>>[
              if (fork != null)
                const PopupMenuItem<_HistoryAction>(
                  value: _HistoryAction.fork,
                  height: AleraTokens.minTapTarget,
                  child: Text('Fork From Here'),
                ),
              if (rewind != null)
                const PopupMenuItem<_HistoryAction>(
                  value: _HistoryAction.rewind,
                  height: AleraTokens.minTapTarget,
                  child: Text('Rewind To Here'),
                ),
            ],
          ),
      ],
    );
  }

  Future<void> _copy(BuildContext context) async {
    final messenger = ScaffoldMessenger.maybeOf(context);
    await Clipboard.setData(ClipboardData(text: text));
    messenger?.showSnackBar(const SnackBar(content: Text('Message copied')));
  }

  /// The system share sheet with the reply's text. On a tablet the sheet
  /// points at the button that opened it.
  Future<void> _share(BuildContext context) async {
    final box = context.findRenderObject() as RenderBox?;
    final origin = box == null || !box.hasSize
        ? null
        : box.localToGlobal(Offset.zero) & box.size;
    await SharePlus.instance.share(
      ShareParams(text: text, sharePositionOrigin: origin),
    );
  }
}
