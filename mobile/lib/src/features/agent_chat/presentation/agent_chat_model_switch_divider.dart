import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:material_ui/material_ui.dart';

/// The divider above a turn that ran with another model or reasoning effort
/// than the turn before, as the desktop draws it: "Model Changed" with what
/// changed, like the context handoff divider.
class const AgentChatModelSwitchDivider({
  super.key,
  required final AgentChatModelSwitch change,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    final label = agentChatModelSwitchLabel(change);
    return Semantics(
      container: true,
      label: '$label from ${change.fromLabel} to ${change.toLabel}',
      child: ExcludeSemantics(
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: AleraTokens.space12),
          child: Row(
            children: <Widget>[
              const Expanded(child: Divider(color: AleraTokens.borderSubtle)),
              const SizedBox(width: AleraTokens.space12),
              Flexible(
                flex: 4,
                child: Wrap(
                  alignment: .center,
                  crossAxisAlignment: .center,
                  spacing: AleraTokens.space6,
                  runSpacing: AleraTokens.space4,
                  children: <Widget>[
                    Text(label, style: style),
                    Text(change.fromLabel, style: style),
                    const Icon(
                      AleraIcons.chevronRight,
                      size: AleraTokens.iconSm,
                      color: AleraTokens.foregroundFaint,
                    ),
                    Text(change.toLabel, style: style),
                  ],
                ),
              ),
              const SizedBox(width: AleraTokens.space12),
              const Expanded(child: Divider(color: AleraTokens.borderSubtle)),
            ],
          ),
        ),
      ),
    );
  }
}
