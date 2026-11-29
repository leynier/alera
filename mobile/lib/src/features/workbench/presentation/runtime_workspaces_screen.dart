import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/errors/user_facing_error_message.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/linked_issues/application/linked_issues_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/hosts/presentation/rename_host_dialog.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/presentation/host_dashboard_screen.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_settings_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_view_prefs_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/background_setup_jobs.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/create_workspace_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_list_body.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _ScreenMenuAction { projects, quotas, settings, hostDetails, renameHost }

/// Host detail screen: the workspace list mirroring the desktop sidebar,
/// with pinning, project grouping, and the parent/child tree.
class const RuntimeWorkspacesScreen({
  super.key,
  required final PairedHostProfile host,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final data = ref.watch(workspaceListControllerProvider(host.id));
    final prefs = ref.watch(mobileViewPrefsControllerProvider(host.id));
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final currentHost =
        ref
            .watch(pairedHostsControllerProvider)
            .value
            ?.where((profile) => profile.id == host.id)
            .firstOrNull ??
        host;
    // Riverpod keeps the previous value on an error state, so hasValue alone
    // would keep the dot green on a dead socket.
    final connected =
        connection is AsyncData && connection.value?.isConnectionUsable == true;
    return Scaffold(
      appBar: AppBar(
        centerTitle: true,
        title: Stack(
          clipBehavior: .none,
          children: <Widget>[
            Text(currentHost.effectiveName, overflow: .ellipsis),
            Positioned(
              right: -AleraTokens.space12,
              top: -AleraTokens.space2,
              child: Semantics(
                label: connected ? 'Host connected' : 'Host disconnected',
                excludeSemantics: true,
                child: AleraStatusDot(
                  active: connected,
                  size: AleraTokens.spaceSm,
                ),
              ),
            ),
          ],
        ),
        actions: <Widget>[
          PopupMenuButton<_ScreenMenuAction>(
            tooltip: 'More Actions',
            onSelected: (action) =>
                _handleMenu(context, ref, action, currentHost),
            itemBuilder: (context) => const <PopupMenuEntry<_ScreenMenuAction>>[
              PopupMenuItem<_ScreenMenuAction>(
                value: .projects,
                child: Text('Projects'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .quotas,
                child: Text('Quotas'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .settings,
                child: Text('Settings'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .hostDetails,
                child: Text('Host Details'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .renameHost,
                child: Text('Rename Host'),
              ),
            ],
          ),
        ],
      ),
      body: SafeArea(
        child: switch ((data, prefs)) {
          (AsyncData(value: final listData), AsyncData())
              when listData.workspaces.isEmpty =>
            Column(
              children: <Widget>[
                RuntimeWorkspacesToolbar(hostId: host.id, data: listData),
                Expanded(
                  child: RefreshIndicator(
                    onRefresh: () => refreshWorkspaceList(ref, host.id),
                    child: const WorkspaceListPlaceholder(
                      child: AleraEmptyState(
                        title: 'No workspaces',
                        message: 'Create a workspace to get started.',
                        icon: AleraIcons.workspaces,
                      ),
                    ),
                  ),
                ),
              ],
            ),
          (
            AsyncData(value: final listData),
            AsyncData(value: final viewPrefs),
          ) =>
            RuntimeWorkspacesListBody(
              hostId: host.id,
              data: listData,
              prefs: viewPrefs,
            ),
          (AsyncError(:final error), _) => Column(
            children: <Widget>[
              RuntimeWorkspacesToolbar(hostId: host.id, data: data.value),
              Expanded(
                child: RefreshIndicator(
                  onRefresh: () => _retryConnection(ref, host.id),
                  child: WorkspaceListPlaceholder(
                    child: _ConnectionError(
                      error: error,
                      onRetry: () {
                        unawaited(_retryConnection(ref, host.id));
                      },
                    ),
                  ),
                ),
              ),
            ],
          ),
          _ => Column(
            children: <Widget>[
              RuntimeWorkspacesToolbar(hostId: host.id, data: data.value),
              const Expanded(child: Center(child: CircularProgressIndicator())),
            ],
          ),
        },
      ),
      floatingActionButton: data.value?.supportsMutations == true
          ? FloatingActionButton(
              tooltip: 'New Workspace',
              onPressed: () {
                ref.read(backgroundSetupJobsProvider.notifier).beginForm();
                Navigator.of(context).push(
                  MaterialPageRoute<bool>(
                    builder: (_) => CreateWorkspaceScreen(
                      hostId: host.id,
                      supportsSharedCheckoutWorkspaces:
                          data.value!.supportsSharedCheckoutWorkspaces,
                      projects: data.value!.projects,
                      workspaces: data.value!.workspaces,
                      sections: data.value!.sections,
                      defaultAgentProfileId: data.value!.defaultAgentProfileId,
                      supportsPromptWorkspaceCreation:
                          data.value!.supportsPromptWorkspaceCreation,
                      supportsPromptImageUpload:
                          data.value!.supportsPromptImageUpload,
                      supportsPromptFileUpload:
                          data.value!.supportsPromptFileUpload,
                      supportsWorkspaceFiles:
                          data.value!.supportsWorkspaceFiles,
                      supportsLinkedIssues: _linkedIssuesSupported(
                        ref,
                        host.id,
                      ),
                    ),
                  ),
                );
              },
              child: const Icon(AleraIcons.add),
            )
          : null,
    );
  }

  Future<void> _retryConnection(WidgetRef ref, String hostId) async {
    try {
      await ref
          .read(hostConnectionControllerProvider(hostId).notifier)
          .requireUsableClient();
    } on Object {
      // The invalidated surface providers below render the connection error.
    } finally {
      ref.invalidate(workspaceListControllerProvider(hostId));
      ref.invalidate(mobileViewPrefsControllerProvider(hostId));
    }
  }

  Future<void> _handleMenu(
    BuildContext context,
    WidgetRef ref,
    _ScreenMenuAction action,
    PairedHostProfile currentHost,
  ) async {
    switch (action) {
      case _ScreenMenuAction.hostDetails:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => HostDashboardScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.projects:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => ProjectsScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.quotas:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => AgentQuotasScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.settings:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => HostSettingsScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.renameHost:
        if (context.mounted) {
          await showRenameHostDialog(context, ref, currentHost);
        }
    }
  }
}

class const _ConnectionError({
  required final Object error,
  required final VoidCallback onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final updateMessage = switch (error) {
      UnsupportedError(:final message?) => message,
      _ => null,
    };
    final updateRequired = error is UnsupportedError;
    return AleraEmptyState(
      title: updateRequired ? 'Update required' : 'Connection failed',
      message:
          updateMessage ??
          (updateRequired
              ? 'Update Alera on this host to use mobile workspaces.'
              : 'Could not load workspaces from this host. Pull down or tap '
                    'Retry to try again.'),
      detail: updateMessage == null ? userFacingErrorMessage(error) : null,
      icon: updateRequired ? AleraIcons.systemUpdate : AleraIcons.cloudOff,
      action: FilledButton.icon(
        onPressed: onRetry,
        icon: const Icon(AleraIcons.sync),
        label: const Text('Retry'),
      ),
    );
  }
}

bool _linkedIssuesSupported(WidgetRef ref, String hostId) =>
    ref.read(linkedIssuesControllerProvider(hostId)).value?.supported ?? false;
