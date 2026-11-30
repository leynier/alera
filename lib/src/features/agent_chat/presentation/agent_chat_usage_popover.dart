import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/surfaces/alera_popover.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

/// Above this share a usage bar turns to the warning tone.
const double _nearLimit = 0.9;

/// How full the context window is, as a ring beside Send, opening a popover
/// with the context window and the provider's usage limits and when each
/// resets. Hidden when the provider reports neither. A [controller] lets the
/// composer's `/usage` command open the popover.
class const AgentChatUsageButton({
  super.key,
  required final AgentChatUsage usage,
  final AleraPopoverController? controller,
}) extends StatefulWidget {
  @override
  State<AgentChatUsageButton> createState() => _AgentChatUsageButtonState();
}

class _AgentChatUsageButtonState extends State<AgentChatUsageButton> {
  AleraPopoverController? _ownedPopover;

  AleraPopoverController get _popover =>
      widget.controller ?? (_ownedPopover ??= AleraPopoverController());

  @override
  void dispose() {
    _ownedPopover?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final usage = widget.usage;
    final fraction = usage.contextFraction;
    if (fraction == null && usage.windows.isEmpty) {
      return const SizedBox.shrink();
    }
    final nearLimit =
        (fraction ?? 0) > _nearLimit ||
        usage.windows.any((window) => window.usedPercent / 100 > _nearLimit);
    return AleraPopover(
      controller: _popover,
      toggleOnAnchorTap: false,
      width: AleraTokens.dialogCompactWidth,
      builder: (context, close) => AgentChatUsageDetails(usage: usage),
      child: IconButton(
        key: const ValueKey<String>('agent-chat-usage'),
        tooltip: fraction == null
            ? 'Usage'
            : 'Context ${(fraction * 100).round()}% Used',
        onPressed: _popover.toggle,
        visualDensity: VisualDensity.compact,
        icon: SizedBox.square(
          dimension: AleraTokens.iconLg,
          child: CircularProgressIndicator(
            value: fraction ?? 0,
            strokeWidth: AleraTokens.strokeSm,
            backgroundColor: AleraTokens.border,
            color: nearLimit
                ? AleraTokens.warning
                : AleraTokens.foregroundMuted,
          ),
        ),
      ),
    );
  }
}

/// The popover body: the context window, then each usage limit with its
/// reset time. Presentational, so it previews and tests without a chat.
class const AgentChatUsageDetails({
  super.key,
  required final AgentChatUsage usage,

  /// The time pace is read against; the current time when null.
  final DateTime? now,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final localizations = MaterialLocalizations.of(context);
    final fraction = usage.contextFraction;
    final used = usage.contextTokens;
    final window = usage.contextWindow;
    final clock = now ?? DateTime.now();
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AleraTokens.space12,
        children: <Widget>[
          Text('Usage', style: theme.textTheme.titleSmall),
          if (fraction != null && used != null && window != null)
            _UsageMeter(
              label: 'Context Window',
              fraction: fraction,
              detail:
                  '${(fraction * 100).round()}% used, '
                  '${localizations.formatDecimal(used)} of '
                  '${localizations.formatDecimal(window)} tokens',
              tick: usage.autoCompactFraction,
              note: switch ((
                usage.autoCompactFraction,
                usage.autoCompactTokens,
              )) {
                (_?, final tokens?) => agentChatAutoCompactNote(
                  localizations.formatDecimal(tokens),
                ),
                _ => null,
              },
            ),
          for (final limit in usage.windows)
            _UsageMeter(
              label: limit.label.isEmpty ? 'Usage Limit' : limit.label,
              fraction: limit.usedPercent / 100,
              detail: switch (limit.resetsAt) {
                null => '${limit.usedPercent.round()}% used',
                final resetsAt =>
                  '${limit.usedPercent.round()}% used, resets '
                      '${_resetLabel(localizations, resetsAt)}',
              },
              // The tick marks the time gone by, so a fill past it runs
              // ahead of pace.
              tick: limit.elapsedShare(clock),
              tickKey: const ValueKey<String>('agent-chat-usage-pace-tick'),
              note: agentChatUsagePaceNote(limit, clock),
            ),
        ],
      ),
    );
  }

  static String _resetLabel(
    MaterialLocalizations localizations,
    DateTime resetsAt,
  ) {
    final local = resetsAt.toLocal();
    return '${localizations.formatShortMonthDay(local)} '
        '${localizations.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
  }
}

class const _UsageMeter({
  required final String label,
  required final double fraction,
  required final String detail,
  // Where the provider compacts on its own, or how much of a usage window
  // has gone by, as a fraction of the bar.
  final double? tick,
  final Key tickKey = const ValueKey<String>(
    'agent-chat-usage-auto-compact-tick',
  ),
  final String? note,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final clamped = fraction.clamp(0.0, 1.0);
    final tick = this.tick;
    final note = this.note;
    return Semantics(
      label: '$label, $detail${note == null ? '' : '. $note'}',
      excludeSemantics: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AleraTokens.space4,
        children: <Widget>[
          Text(label, style: theme.textTheme.bodySmall),
          LayoutBuilder(
            builder: (context, constraints) => Stack(
              clipBehavior: Clip.none,
              children: <Widget>[
                ClipRRect(
                  borderRadius: BorderRadius.circular(AleraTokens.radiusXs),
                  child: LinearProgressIndicator(
                    value: clamped,
                    minHeight: AleraTokens.space4,
                    backgroundColor: AleraTokens.border,
                    color: clamped > _nearLimit
                        ? AleraTokens.warning
                        : AleraTokens.foregroundMuted,
                  ),
                ),
                if (tick != null)
                  Positioned(
                    key: tickKey,
                    left: (constraints.maxWidth * tick).clamp(
                      0,
                      constraints.maxWidth - 1,
                    ),
                    top: -AleraTokens.space2,
                    bottom: -AleraTokens.space2,
                    width: 1,
                    child: const ColoredBox(color: AleraTokens.foreground),
                  ),
              ],
            ),
          ),
          Text(
            detail,
            style: theme.textTheme.labelSmall?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
          if (note != null)
            Text(
              note,
              style: theme.textTheme.labelSmall?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
        ],
      ),
    );
  }
}

/// "Ahead of pace · 40% of the window left", or null when the window's
/// timing is unknown.
String? agentChatUsagePaceNote(AgentChatUsageWindow window, DateTime now) {
  final pace = window.pace(now);
  final elapsed = window.elapsedShare(now);
  if (pace == null || elapsed == null) return null;
  return '${pace.label} · ${((1 - elapsed) * 100).round()}% of the window left';
}
