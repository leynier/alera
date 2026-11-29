import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/errors/action_failure_feedback.dart';
import 'package:alera_mobile/src/core/errors/user_facing_error_message.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera_mobile/src/features/agent_provider_settings/presentation/agent_providers_screen.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/projects/presentation/remote_directory_picker_screen.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_restart_result.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:alera_mobile/src/features/settings/domain/portable_host_settings.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_agent_tools_section.dart';
import 'package:alera_mobile/src/features/voice/presentation/mobile_voice_settings_screen.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const HostSettingsScreen({
  super.key,
  required final PairedHostProfile host,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final settings = ref.watch(hostSettingsControllerProvider(host.id));
    final settingsValue = settings.value;
    ref.listen(hostSettingsControllerProvider(host.id), (previous, next) {
      if (next.hasError && previous?.error != next.error) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(userFacingErrorMessage(next.error))),
        );
      }
    });
    return Scaffold(
      appBar: AppBar(title: const Text('Host Settings')),
      body: SafeArea(
        child: settingsValue != null
            ? _SettingsBody(host: host, settings: settingsValue)
            : settings.hasError
            ? _UnsupportedSettings(
                error: settings.error!,
                onRetry: () =>
                    ref.invalidate(hostSettingsControllerProvider(host.id)),
              )
            : const Center(child: CircularProgressIndicator()),
      ),
    );
  }
}

class const _SettingsBody({
  required final PairedHostProfile host,
  required final PortableHostSettings settings,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final controller = ref.read(
      hostSettingsControllerProvider(host.id).notifier,
    );
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final supportsRuntimeRestart =
        connection.value?.supportsRuntimeRestart == true;
    return ListView(
      padding: AleraTokens.pagePadding,
      children: <Widget>[
        const _ScopeBanner(),
        const SizedBox(height: AleraTokens.spaceXl),
        Text('General', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: AleraTokens.spaceSm),
        Card(
          child: Column(
            children: <Widget>[
              ListTile(
                leading: const Icon(Icons.folder_outlined),
                title: const Text('Workspace Directory'),
                subtitle: Text(
                  settings.workspaceDirectory ?? 'Host default',
                  overflow: .ellipsis,
                  style: const TextStyle(
                    fontFamily: AleraTokens.monoFontFamily,
                  ),
                ),
                trailing: PopupMenuButton<String>(
                  tooltip: 'More Actions',
                  onSelected: (value) async {
                    if (value == 'reset') {
                      await controller.updateWorkspaceDirectory(null);
                      return;
                    }
                    final path = await Navigator.of(context).push<String>(
                      MaterialPageRoute<String>(
                        builder: (_) => RemoteDirectoryPickerScreen(
                          hostId: host.id,
                          actionLabel: 'Use This Folder',
                        ),
                      ),
                    );
                    if (path != null) {
                      await controller.updateWorkspaceDirectory(path);
                    }
                  },
                  itemBuilder: (_) => const <PopupMenuEntry<String>>[
                    PopupMenuItem(
                      value: 'choose',
                      child: Text('Choose Folder'),
                    ),
                    PopupMenuItem(
                      value: 'reset',
                      child: Text('Use Host Default'),
                    ),
                  ],
                ),
              ),
              SwitchListTile(
                value: settings.confirmProjectRemoval,
                onChanged: controller.setConfirmProjectRemoval,
                title: const Text('Confirm Project Removal'),
                subtitle: const Text('Ask before removing project metadata.'),
              ),
              SwitchListTile(
                value: settings.confirmWorkspaceRemoval,
                onChanged: controller.setConfirmWorkspaceRemoval,
                title: const Text('Confirm Workspace Removal'),
                subtitle: const Text(
                  'Ask before removing a managed workspace.',
                ),
              ),
              if (settings.deleteAgentSessionsOnWorkspaceRemoval
                  case final deleteAgentSessions?)
                SwitchListTile(
                  value: deleteAgentSessions,
                  onChanged:
                      controller.setDeleteAgentSessionsOnWorkspaceRemoval,
                  title: const Text('Delete Agent Sessions With Workspace'),
                  subtitle: const Text(
                    'Also delete the local agent conversations of a removed workspace. This cannot be undone.',
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.spaceXl),
        if (supportsRuntimeRestart) ...<Widget>[
          Text('Runtime', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: AleraTokens.spaceSm),
          Card(
            child: ListTile(
              leading: const Icon(Icons.restart_alt),
              title: const Text('Restart Runtime'),
              subtitle: const Text(
                'Restart the runtime host and reconnect this app.',
              ),
              onTap: () => _restartRuntime(context, ref, host.id),
            ),
          ),
          const SizedBox(height: AleraTokens.spaceXl),
        ],
        Text('Manage', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: AleraTokens.spaceSm),
        Card(
          child: Column(
            children: <Widget>[
              _NavigationTile(
                icon: Icons.account_tree_outlined,
                title: 'Projects',
                scope: 'On this host',
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => ProjectsScreen(host: host),
                  ),
                ),
              ),
              _NavigationTile(
                icon: Icons.speed_outlined,
                title: 'Quotas',
                scope: 'On this host',
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => AgentQuotasScreen(host: host),
                  ),
                ),
              ),
              if (ref.watch(agentChatSupportedProvider(host.id)).value == true)
                _NavigationTile(
                  icon: Icons.smart_toy_outlined,
                  title: 'Providers',
                  scope: 'Agents for Agent Chat tabs',
                  onTap: () => Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => AgentProvidersScreen(hostId: host.id),
                    ),
                  ),
                ),
              if (connection.value?.supportsVoiceHomeAgent == true)
                _NavigationTile(
                  icon: Icons.record_voice_over_outlined,
                  title: 'Voice',
                  scope: 'On this host',
                  onTap: () => Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => MobileVoiceSettingsScreen(host: host),
                    ),
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.spaceXl),
        HostAgentToolsSection(hostId: host.id),
        const SizedBox(height: AleraTokens.spaceXl),
        Text('Status Hooks', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: AleraTokens.spaceSm),
        Card(
          child: Column(
            children: <Widget>[
              for (final agent in supportedAgentHooks)
                SwitchListTile(
                  value: settings.agentStatusHooks[agent] == true,
                  onChanged: (value) => controller.setAgentHook(agent, value),
                  title: Text(
                    agent == 'fx'
                        ? 'fx Status'
                        : '${agentHookLabels[agent]} Hooks',
                  ),
                  subtitle: Text(
                    agent == 'fx'
                        ? 'Report status through the built-in Herdr integration on macOS and Linux.'
                        : 'Report direct terminal agent status.',
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

Future<void> _restartRuntime(
  BuildContext context,
  WidgetRef ref,
  String hostId,
) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => const AleraConfirmDialog(
      title: 'Restart Runtime?',
      message: 'Restarting disconnects every client. Active terminals, agents, and background jobs must stop first.',
      confirmLabel: 'Restart Runtime',
    ),
  );
  if (confirmed != true || !context.mounted) {
    return;
  }

  final controller = ref.read(
    hostConnectionControllerProvider(hostId).notifier,
  );
  try {
    await controller.restartRuntime();
  } on RuntimeRestartBusyException catch (busy) {
    if (!context.mounted) {
      return;
    }
    final force = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: 'Force Restart Runtime?',
        message: busy.confirmationMessage,
        confirmLabel: 'Force Restart',
        destructive: true,
      ),
    );
    if (force != true) {
      return;
    }
    try {
      await controller.restartRuntime(force: true);
    } on Object catch (error, stackTrace) {
      _showRestartFailure(
        context.mounted ? ScaffoldMessenger.of(context) : null,
        error,
        stackTrace,
      );
      return;
    }
  } on Object catch (error, stackTrace) {
    _showRestartFailure(
      context.mounted ? ScaffoldMessenger.of(context) : null,
      error,
      stackTrace,
    );
    return;
  }
  if (context.mounted) {
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('Runtime restarting')));
  }
}

void _showRestartFailure(
  ScaffoldMessengerState? messenger,
  Object error,
  StackTrace stackTrace,
) {
  showActionFailure(
    messenger,
    action: 'restart runtime',
    error: error,
    stackTrace: stackTrace,
  );
}

class const _ScopeBanner() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: AleraTokens.surfaceVariant,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: AleraTokens.border),
      ),
      child: const Padding(
        padding: AleraTokens.contentPadding,
        child: Row(
          children: <Widget>[
            Icon(Icons.sync_outlined, color: AleraTokens.info),
            SizedBox(width: AleraTokens.spaceMd),
            Expanded(
              child: Text(
                'Host settings sync live with every connected Alera client.',
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const _NavigationTile({
  required final IconData icon,
  required final String title,
  required final String scope,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: Icon(icon),
      title: Text(title),
      subtitle: Text(scope),
      trailing: const Icon(Icons.chevron_right),
      onTap: onTap,
    );
  }
}

class const _UnsupportedSettings({
  required final Object error,
  required final VoidCallback onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return switch (error) {
      UnsupportedError(:final message?) => AleraEmptyState(
        icon: AleraIcons.systemUpdate,
        title: 'Update required',
        message: message,
      ),
      _ => AleraEmptyState(
        icon: AleraIcons.loadFailed,
        title: 'Could not load host settings',
        message: 'Check the connection to the host and try again.',
        detail: userFacingErrorMessage(error),
        action: FilledButton.icon(
          onPressed: onRetry,
          icon: const Icon(AleraIcons.refresh),
          label: const Text('Retry'),
        ),
      ),
    };
  }
}
