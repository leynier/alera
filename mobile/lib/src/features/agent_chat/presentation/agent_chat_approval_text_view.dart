import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

/// Text an approval asks about (a command, a path, the agent's reason) with
/// every character a screen would not draw shown by name and tinted, so a
/// bidi override or a zero-width payload cannot be approved unseen. Text too
/// long to lay out shows its beginning, a note, and its end.
class const AgentChatApprovalTextView({
  super.key,
  required final String text,
  final TextStyle? style,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final scan = agentChatApprovalTextParts(text);
    final base = style ?? Theme.of(context).textTheme.bodyMedium;
    if (scan.hiddenLength == 0) {
      return SelectableText.rich(_span(scan.parts), style: base);
    }
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .start,
      spacing: AleraTokens.space4,
      children: <Widget>[
        SelectableText.rich(_span(scan.parts), style: base),
        Text(
          agentChatApprovalTextHiddenNote(scan.hiddenLength),
          style: Theme.of(context).textTheme.bodySmall
              ?.copyWith(color: AleraTokens.warning),
        ),
        SelectableText.rich(_span(scan.tail), style: base),
      ],
    );
  }
}

TextSpan _span(List<AgentChatApprovalTextPart> parts) => TextSpan(
  children: <InlineSpan>[
    for (final part in parts)
      TextSpan(
        text: part.text,
        style: part.named ? const TextStyle(color: AleraTokens.warning) : null,
      ),
  ],
);
