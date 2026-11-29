import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_shimmer_text.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

enum AgentChatNoticeTone { muted, warning, error }

class const AgentChatNoticeRow({
  super.key,
  required final IconData icon,
  required final String message,
  final AgentChatNoticeTone tone = AgentChatNoticeTone.muted,
  final bool shimmer = false,
}) extends StatelessWidget {
  /// A notice row in the look of its agent's [level]; one without a level
  /// stays a muted info row.
  factory AgentChatNoticeRow.leveled({
    Key? key,
    required AgentChatNoticeLevel? level,
    required String message,
  }) => AgentChatNoticeRow(
    key: key,
    message: message,
    icon: switch (level) {
      AgentChatNoticeLevel.warning ||
      AgentChatNoticeLevel.error => AleraIcons.warning,
      _ => AleraIcons.info,
    },
    tone: switch (level) {
      AgentChatNoticeLevel.warning => AgentChatNoticeTone.warning,
      AgentChatNoticeLevel.error => AgentChatNoticeTone.error,
      _ => AgentChatNoticeTone.muted,
    },
  );

  @override
  Widget build(BuildContext context) {
    final color = switch (tone) {
      AgentChatNoticeTone.muted => AleraTokens.foregroundMuted,
      AgentChatNoticeTone.warning => AleraTokens.warning,
      AgentChatNoticeTone.error => AleraTokens.error,
    };
    final style = Theme.of(context).textTheme.bodySmall?.copyWith(color: color);
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space6,
        vertical: AleraTokens.space4,
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.only(top: AleraTokens.space2),
            child: Icon(icon, size: AleraTokens.iconSm, color: color),
          ),
          const SizedBox(width: AleraTokens.space6),
          Expanded(
            child: shimmer
                ? AleraShimmerText(text: message, style: style)
                : Text(message, style: style),
          ),
        ],
      ),
    );
  }
}
