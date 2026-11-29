import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/domain/agent_chat_view_state.dart';
import 'package:flutter/widgets.dart';

/// Why Send waits: no agent yet, or one the host cannot run right now.
String? agentChatProviderProblem(
  AgentChatViewState view,
  AgentChatProviderInstance? instance,
  String agentLabel,
) {
  if (view.unselected) {
    return 'This chat has no agent yet. Pick one from the chip below.';
  }
  if (instance == null) return null;
  if (!instance.enabled) return '$agentLabel is turned off on this host.';
  if (!instance.available) {
    return instance.unavailableReason ??
        '$agentLabel is not available on this host.';
  }
  return null;
}

/// The chat's model as the composer chip reads it.
String agentChatTabModelLabel(
  AgentChatViewState view,
  AgentChatProviderInstance? instance,
) {
  final model = view.selection?.model;
  if (model == null) return agentChatProviderDefaultLabel;
  return instance?.modelById(model)?.label ?? model;
}

/// Puts [selection] into the [composer] draft as a Markdown quote and moves
/// the caret after it, ready for the person's reply.
void agentChatQuoteIntoComposer(
  TextEditingController composer,
  FocusNode focusNode,
  String selection,
) {
  final text = agentChatQuoteIntoDraft(composer.text, selection);
  if (text == composer.text) return;
  composer.value = TextEditingValue(
    text: text,
    selection: TextSelection.collapsed(offset: text.length),
  );
  focusNode.requestFocus();
}
