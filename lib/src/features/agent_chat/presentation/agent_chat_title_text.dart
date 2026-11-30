import 'package:alera/src/design_system/feedback/alera_shimmer_text.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_title_actions.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// A chat's title on one line, glimmering while a title job runs for it, as
/// in its tab chip and sidebar row.
class const AgentChatTitleText({
  super.key,
  required final AgentChatRef chat,
  required final String title,
  final TextStyle? style,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (watchAgentChatTitleGenerating(ref, chat)) {
      return Semantics(
        label: '$title, regenerating title',
        excludeSemantics: true,
        child: AleraShimmerText(
          key: const ValueKey<String>('agent-chat-title-glimmer'),
          text: title,
          style: style,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
      );
    }
    return Text(
      title,
      maxLines: 1,
      softWrap: false,
      overflow: TextOverflow.ellipsis,
      style: style,
    );
  }
}
