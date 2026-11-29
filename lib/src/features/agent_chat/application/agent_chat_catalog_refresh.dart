import 'package:alera/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

final AgentChatCatalogRefreshThrottle _throttle =
    AgentChatCatalogRefreshThrottle();

/// Asks the runtime to look for new models when a model picker opens, at
/// most once per [agentChatCatalogRefreshInterval] for [workspaceId]. The
/// open picker keeps its rows; the refreshed catalog replaces them when the
/// runtime answers. A failed refresh is forgotten so the next open retries.
Future<void> refreshAgentChatCatalogOnOpen(
  ProviderContainer container,
  String workspaceId,
) async {
  if (!_throttle.claim(workspaceId)) return;
  try {
    await container
        .read(agentChatRepositoryProvider)
        .providers(workspaceId: workspaceId, refreshModels: true);
    container.invalidate(agentChatProviderCatalogProvider(workspaceId));
  } on Object {
    _throttle.release(workspaceId);
  }
}
