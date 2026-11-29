import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_composer_menu.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

/// A model `@` can name for the agent, with the provider instance that
/// serves it.
typedef AgentChatModelMention = ({
  AgentChatProviderInstance instance,
  AgentChatModelOption model,
});

const int _maxModelMentions = 6;

/// The models of enabled providers whose label, id or provider matches
/// every word of [query], in catalog order. Any model can be named, not only
/// ones this chat could switch to, so the agent can be asked to delegate to
/// it.
List<AgentChatModelMention> agentChatModelMentions(
  List<AgentChatProviderInstance> providers,
  String query,
) {
  final terms = query
      .toLowerCase()
      .split(RegExp(r'\s+'))
      .where((term) => term.isNotEmpty)
      .toList();
  final mentions = <AgentChatModelMention>[];
  for (final instance in providers) {
    if (!instance.enabled || !instance.available) continue;
    for (final model in instance.models) {
      if (model.id == null) continue;
      final haystack = '${model.label} ${model.id} ${instance.label}'
          .toLowerCase();
      if (terms.every(haystack.contains)) {
        mentions.add((instance: instance, model: model));
        if (mentions.length == _maxModelMentions) return mentions;
      }
    }
  }
  return mentions;
}

/// The reference a picked model leaves in the prompt: a Markdown link the
/// agent reads as the provider instance and model id, such as
/// `[GPT-5.5](model:codex/gpt-5.5) `.
String agentChatModelMentionInsertion(AgentChatModelMention mention) {
  final label = mention.model.label.replaceAll(RegExp(r'[\[\]]'), '');
  return '[$label](model:${mention.instance.id}/${mention.model.id}) ';
}

AleraComposerMenuItem agentChatModelMentionItem(
  AgentChatModelMention mention,
) => AleraComposerMenuItem(
  id: 'model:${mention.instance.id}/${mention.model.id}',
  label: mention.model.label,
  detail: mention.instance.label,
  leading: const Icon(
    AleraIcons.agent,
    size: AleraTokens.iconMd,
    color: AleraTokens.foregroundMuted,
  ),
);
