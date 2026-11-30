import 'package:alera_mobile/src/core/errors/action_failure_feedback.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Future<void> closeWorkspaceAgentTerminal(
  BuildContext context,
  WidgetRef ref,
  AgentPresenceSummary status, {
  required String hostId,
  required String workspaceId,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) => AleraConfirmDialog(
      title: 'Close Agent Terminal',
      message: 'Close the ${agentDisplayName(status.agentType)} terminal?',
      confirmLabel: 'Close',
    ),
  );
  if (confirmed != true || !context.mounted) {
    return;
  }
  try {
    // Close via host clients directly. tabsControllerProvider is autoDispose
    // and usually has no watchers on the workspace list, so routing through
    // it can dispose mid-await and throw on the notifier's Ref.
    final terminalClient = await ref.read(
      terminalClientProvider(hostId).future,
    );
    try {
      await terminalClient.terminateSession(status.terminalSessionId);
    } on Object {
      // A tab whose session already exited still gets removed below.
    }
    final workspaceClient = await ref.read(
      workspaceClientProvider(hostId).future,
    );
    await workspaceClient.removeTab(status.tabId);
    ref.invalidate(workspaceListControllerProvider(hostId));
    ref.invalidate(tabsControllerProvider(hostId, workspaceId));
  } on Object catch (error, stackTrace) {
    showActionFailure(
      context.mounted ? ScaffoldMessenger.of(context) : null,
      action: 'close agent terminal',
      error: error,
      stackTrace: stackTrace,
    );
  }
}
