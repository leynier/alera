import 'package:alera_agent_chat/src/agent_chat_composer_labels.dart';
import 'package:alera_agent_chat/src/agent_chat_modes.dart';
import 'package:alera_agent_chat/src/agent_chat_session.dart';

/// A model or reasoning effort change between two turns on the same
/// provider. A provider change is a context handoff instead, which has its
/// own divider. Only a change both turns recorded counts, so a turn from an
/// older runtime that kept no effort never reads as a switch.
class const AgentChatModelSwitch({
  final String? fromModel,
  final String? toModel,
  final String? fromEffort,
  final String? toEffort,
}) {
  static AgentChatModelSwitch? between(
    AgentChatTurn? previous,
    AgentChatTurn? next,
  ) {
    if (previous == null || next == null) return null;
    if (previous.provider == null ||
        previous.provider != next.provider ||
        previous.providerInstanceId != next.providerInstanceId) {
      return null;
    }
    final modelChanged = _changed(previous.model, next.model);
    final effortChanged = _changed(
      previous.reasoningEffort,
      next.reasoningEffort,
    );
    if (!modelChanged && !effortChanged) return null;
    return AgentChatModelSwitch(
      fromModel: modelChanged ? previous.model : null,
      toModel: modelChanged ? next.model : null,
      fromEffort: effortChanged ? previous.reasoningEffort : null,
      toEffort: effortChanged ? next.reasoningEffort : null,
    );
  }

  bool get modelChanged => toModel != null;
  bool get effortChanged => toEffort != null;

  /// What the earlier turn ran with, naming only what changed, such as
  /// "gpt-5 High Effort".
  String get fromLabel => _side(fromModel, fromEffort);

  /// What the later turn runs with, naming only what changed.
  String get toLabel => _side(toModel, toEffort);

  @override
  bool operator ==(Object other) =>
      other is AgentChatModelSwitch &&
      other.fromModel == fromModel &&
      other.toModel == toModel &&
      other.fromEffort == fromEffort &&
      other.toEffort == toEffort;

  @override
  int get hashCode => Object.hash(fromModel, toModel, fromEffort, toEffort);
}

bool _changed(String? before, String? after) =>
    before != null && after != null && before != after;

String _side(String? model, String? effort) => <String>[
  ?model,
  if (effort != null) '${agentChatEffortLabel(effort)} Effort',
].join(' ');

/// The label of the divider: "Model Changed", "Effort Changed" or both.
String agentChatModelSwitchLabel(AgentChatModelSwitch change) =>
    switch ((change.modelChanged, change.effortChanged)) {
      (true, true) => 'Model and Effort Changed',
      (true, false) => 'Model Changed',
      _ => 'Effort Changed',
    };

/// What a starting turn shows in place of "Working" until its first output:
/// the step the provider reports, or "Starting" while its process starts.
/// Null when the session is neither.
String? agentChatStartupLabel(AgentChatSession session) {
  final phase = session.startupPhase;
  if (phase != null) return agentChatStartupPhaseLabel(phase);
  return session.status == AgentChatSessionStatus.starting ? 'Starting' : null;
}

/// A reported startup phase in words; one a client does not know reads as
/// "Starting".
String agentChatStartupPhaseLabel(String phase) => switch (phase) {
  'connecting' => 'Connecting',
  'auth' => 'Authenticating',
  'mcp' => 'Starting MCP servers',
  'resume' => 'Resuming session',
  'plugins' => 'Loading plugins',
  'hooks' => 'Loading hooks',
  'skills' => 'Loading rules and skills',
  _ => 'Starting',
};
