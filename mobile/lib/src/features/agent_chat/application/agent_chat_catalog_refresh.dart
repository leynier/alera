import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

final AgentChatCatalogRefreshThrottle _throttle =
    AgentChatCatalogRefreshThrottle();

/// Asks the host to look for new models when the model picker opens, at
/// most once per [agentChatCatalogRefreshInterval] for a host and workspace.
/// Null when the last refresh is too recent: the picker shows the catalog it
/// has. Otherwise the newer list, which also replaces the cached catalog.
Future<List<AgentChatProviderInstance>>? refreshAgentChatCatalogOnOpen(
  WidgetRef ref,
  String hostId,
  String workspaceId,
) {
  final key = '$hostId/$workspaceId';
  if (!_throttle.claim(key)) return null;
  Future<List<AgentChatProviderInstance>> refresh() async {
    try {
      final repository = await ref.read(
        agentChatRepositoryProvider(hostId).future,
      );
      final providers = await repository.providers(
        workspaceId: workspaceId,
        refreshModels: true,
      );
      ref.invalidate(agentChatProvidersProvider(hostId, workspaceId));
      return providers;
    } on Object {
      _throttle.release(key);
      rethrow;
    }
  }

  return refresh();
}
