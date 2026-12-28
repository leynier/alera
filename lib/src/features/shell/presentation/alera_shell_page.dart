import 'package:alera/src/features/error_reporting/application/user_facing_error_message.dart';
import 'package:alera/src/features/workbench/presentation/workspace_details_overlay.dart';

import 'dart:async';

import 'package:alera/src/features/activity/presentation/activity_attention_control.dart';
import 'package:alera/src/features/activity/application/activity_notifications.dart';
import 'package:alera/src/features/inbox/application/inbox_notifications.dart';
import 'package:alera/src/features/shell/application/shell_overlay_page.dart';
import 'package:alera/src/features/shell/presentation/shell_overlay_page_view.dart';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_launch_scope.dart';
import 'package:alera/src/features/agent_profiles/application/agent_profile_providers.dart';
import 'package:alera/src/features/agent_profiles/domain/agent_profile.dart';
import 'package:alera/src/features/agent_status/application/runtime_agent_status_sync.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_status_bar.dart';
import 'package:alera/src/features/keep_alive/application/keep_alive_providers.dart';
import 'package:alera/src/features/keep_alive/presentation/keep_alive_status_bar.dart';
import 'package:alera/src/features/voice/presentation/voice_status_bar_control.dart';
import 'package:alera/src/features/remote_hosts/application/remote_host_link_toasts.dart';
import 'package:alera/src/features/remote_hosts/presentation/remote_host_link_toast_listener.dart';
import 'package:alera/src/features/remote_hosts/presentation/remote_hosts_status_bar_control.dart';
import 'package:alera/src/features/runtime_host/presentation/runtime_host_status_bar.dart';
import 'package:alera/src/features/resource_manager/presentation/resource_status_bar_control.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/app_menu/presentation/alera_app_menu_scope.dart';
import 'package:alera/src/features/chat_tasks/application/chat_attention_notifications.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/application/keyboard_command_dispatcher.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_shortcuts_scope.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/pull_requests/application/workspace_pull_request_monitor_providers.dart';
import 'package:alera/src/features/pull_requests/application/workspace_pull_request_notification_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workbench_tab_attention.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/presentation/workspace_context_sidebar.dart';
import 'package:alera/src/features/workbench/presentation/project_workbench_sidebar.dart';
import 'package:alera/src/features/workbench/presentation/welcome_dashboard.dart';
import 'package:alera/src/features/workbench/application/terminal_driver_presence_controller.dart';
import 'package:alera/src/features/workbench/presentation/mobile_driver_overlay.dart';
import 'package:alera/src/features/workbench/presentation/agent_profile_launch_dialog.dart';
import 'package:alera/src/features/workbench/presentation/background_setup_job_host.dart';
import 'package:alera/src/features/workbench/presentation/workbench_pane_focus_registry.dart';
import 'package:alera/src/features/workbench/presentation/workspace_tab_questions.dart';
import 'package:alera/src/features/workbench/presentation/workspace_workbench_view.dart';
import 'package:alera/src/features/workbench/presentation/workspace_terminal_refresh.dart';
import 'package:alera/src/features/settings/presentation/github_star_prompt_watch.dart';
import 'package:alera/src/features/workspace_focus/application/workspace_focus_providers.dart';
import 'package:alera/src/features/shell/presentation/alera_shell_status_views.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera/src/features/workbench/domain/workspace_panel.dart';
import 'package:alera/src/features/workbench/domain/workspace_panel_width.dart';
import 'package:alera/src/features/workbench/presentation/workspace_panel_view.dart';

part 'alera_shell_page_body.dart';
part 'alera_shell_page_coordinators.dart';
part 'alera_shell_page_body_tools.dart';
part 'alera_shell_page_body_content.dart';
part 'alera_shell_page_workspace_panel.dart';

class const AleraShellPage({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final dbAsync = ref.watch(aleraDatabaseProvider);
    return dbAsync.when(
      loading: () => const AleraShellLoadingView(),
      error: (error, _) =>
          AleraShellDatabaseErrorView(error: userFacingErrorMessage(error)),
      data: (_) => const GitHubStarPromptWatch(
        child: _ShownWorkspaceTabs(child: _AleraShellPageBody()),
      ),
    );
  }
}

class const _ShownWorkspaceTabs({required final Widget child})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final (workspaceId, tabs) = ref.watch(
      workbenchControllerProvider.select((state) {
        final id = state.activeWorkspace?.id;
        return (
          id,
          id == null ? const <WorkspaceTabRecord>[] : state.tabsFor(id),
        );
      }),
    );
    return WorkspaceTabQuestions(
      workspaceId: workspaceId,
      tabs: tabs,
      child: child,
    );
  }
}

class const _AleraShellPageBody() extends ConsumerStatefulWidget {
  @override
  ConsumerState<_AleraShellPageBody> createState() =>
      _AleraShellPageBodyState();
}

String buildRawLogClipboardText(List<String> logs) {
  return logs.join('\n');
}
