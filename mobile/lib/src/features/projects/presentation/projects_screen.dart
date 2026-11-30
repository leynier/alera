import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/errors/action_failure_feedback.dart';
import 'package:alera_mobile/src/core/errors/user_facing_error_message.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/projects/application/projects_controller.dart';
import 'package:alera_mobile/src/features/projects/domain/project_management_models.dart';
import 'package:alera_mobile/src/features/projects/presentation/project_creation_dialogs.dart';
import 'package:alera_mobile/src/features/projects/presentation/project_removal_dialog.dart';
import 'package:alera_mobile/src/features/projects/presentation/project_setup_screen.dart';
import 'package:alera_mobile/src/features/projects/presentation/remote_directory_picker_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _ProjectAction { rename, setup, remove }

class const ProjectsScreen({super.key, required final PairedHostProfile host})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(projectsControllerProvider(host.id));
    return Scaffold(
      appBar: AppBar(title: const Text('Projects')),
      body: SafeArea(
        child: switch (state) {
          AsyncData(value: final snapshot) when !snapshot.supported =>
            const _UnsupportedState(),
          AsyncData(value: final snapshot) => RefreshIndicator(
            onRefresh: () async {
              ref.invalidate(projectsControllerProvider(host.id));
              await ref.read(projectsControllerProvider(host.id).future);
            },
            child: CustomScrollView(
              physics: const AlwaysScrollableScrollPhysics(),
              slivers: <Widget>[
                if (snapshot.cloneJobs.isNotEmpty)
                  SliverPadding(
                    padding: const EdgeInsets.fromLTRB(
                      AleraTokens.spaceLg,
                      AleraTokens.spaceLg,
                      AleraTokens.spaceLg,
                      0,
                    ),
                    sliver: SliverList.list(
                      children: <Widget>[
                        for (final job in snapshot.cloneJobs.take(5))
                          _CloneJobCard(
                            job: job,
                            onCancel: job.isActive
                                ? () => ref
                                      .read(
                                        projectsControllerProvider(host.id)
                                            .notifier,
                                      )
                                      .cancelClone(job.id)
                                : null,
                            onOpen: job.workspaceId == null
                                ? null
                                : () => _openWorkspace(
                                    context,
                                    ref,
                                    job.workspaceId!,
                                  ),
                          ),
                      ],
                    ),
                  ),
                if (snapshot.projects.isEmpty)
                  const SliverFillRemaining(
                    hasScrollBody: false,
                    child: _EmptyProjects(),
                  )
                else
                  SliverPadding(
                    padding: const EdgeInsets.only(
                      top: AleraTokens.spaceMd,
                      bottom: AleraTokens.spaceXxl * 3,
                    ),
                    sliver: SliverList.builder(
                      itemCount: snapshot.projects.length,
                      itemBuilder: (context, index) {
                        final project = snapshot.projects[index];
                        return _ProjectListTile(
                          project: project,
                          onAction: (action) => _handleProjectAction(
                            context,
                            ref,
                            project,
                            action,
                          ),
                        );
                      },
                    ),
                  ),
              ],
            ),
          ),
          AsyncError(:final error) => _ErrorState(
            error: error,
            onRetry: () => unawaited(
              ref
                  .read(hostConnectionControllerProvider(host.id).notifier)
                  .reconnectNow(),
            ),
          ),
          _ => const Center(child: CircularProgressIndicator()),
        },
      ),
      floatingActionButton: state.value?.supported == true
          ? FloatingActionButton.extended(
              onPressed: () => _addProject(context, ref),
              icon: const Icon(Icons.add),
              label: const Text('Add Project'),
            )
          : null,
    );
  }

  Future<void> _addProject(BuildContext context, WidgetRef ref) async {
    final choice = await showAddProjectSheet(context);
    if (!context.mounted || choice == null) return;
    switch (choice) {
      case AddProjectChoice.existingFolder:
        final path = await Navigator.of(context).push<String>(
          MaterialPageRoute<String>(
            builder: (_) => RemoteDirectoryPickerScreen(
              hostId: host.id,
              actionLabel: 'Choose Project',
            ),
          ),
        );
        if (!context.mounted || path == null) return;
        final name = await showOptionalProjectNameDialog(context, path);
        if (!context.mounted || name == null) return;
        try {
          final result = await ref
              .read(projectsControllerProvider(host.id).notifier)
              .registerProject(path: path, name: name);
          final initialWorkspace = result.initialWorkspace;
          if (context.mounted && initialWorkspace != null) {
            await Navigator.of(context).push<void>(
              MaterialPageRoute<void>(
                builder: (_) => WorkspaceTabsScreen(
                  hostId: host.id,
                  workspace: initialWorkspace,
                ),
              ),
            );
          }
        } on Object catch (error, stackTrace) {
          _showError(
            context.mounted ? ScaffoldMessenger.of(context) : null,
            'add the project',
            error,
            stackTrace,
          );
        }
      case AddProjectChoice.cloneRepository:
        final draft = await showDialog<CloneProjectDraft>(
          context: context,
          builder: (_) => CloneProjectDialog(hostId: host.id),
        );
        if (!context.mounted || draft == null) return;
        try {
          await ref
              .read(projectsControllerProvider(host.id).notifier)
              .startClone(
                url: draft.url,
                parentPath: draft.parentPath,
                directoryName: draft.directoryName,
                name: draft.projectName,
              );
        } on Object catch (error, stackTrace) {
          _showError(
            context.mounted ? ScaffoldMessenger.of(context) : null,
            'clone the repository',
            error,
            stackTrace,
          );
        }
    }
  }

  Future<void> _handleProjectAction(
    BuildContext context,
    WidgetRef ref,
    ProjectSummary project,
    _ProjectAction action,
  ) async {
    switch (action) {
      case _ProjectAction.rename:
        final name = await showDialog<String>(
          context: context,
          builder: (_) => AleraRenameDialog(
            title: 'Rename Project',
            labelText: 'Project Name',
            initialValue: project.name,
          ),
        );
        if (name == null) return;
        try {
          await ref
              .read(projectsControllerProvider(host.id).notifier)
              .renameProject(project.id, name);
        } on Object catch (error, stackTrace) {
          _showError(
            context.mounted ? ScaffoldMessenger.of(context) : null,
            'rename the project',
            error,
            stackTrace,
          );
        }
      case _ProjectAction.setup:
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) =>
                ProjectSetupScreen(hostId: host.id, project: project),
          ),
        );
      case _ProjectAction.remove:
        try {
          var confirmRemoval = true;
          try {
            confirmRemoval = (await ref.read(
              hostSettingsControllerProvider(host.id).future,
            )).confirmProjectRemoval;
          } on Object {
            // Older runtimes retain the safe confirmation behavior.
          }
          final dependencies = await ref
              .read(projectsControllerProvider(host.id).notifier)
              .removalDependencies(project.id);
          if (!context.mounted) return;
          if (!confirmRemoval && dependencies.isEmpty) {
            await ref
                .read(projectsControllerProvider(host.id).notifier)
                .removeProject(project.id);
            return;
          }
          final preview = await ref
              .read(projectsControllerProvider(host.id).notifier)
              .previewRemoval(project.id);
          if (!context.mounted) return;
          final confirmed = await showProjectRemovalDialog(
            context,
            projectName: project.name,
            preview: preview,
            dependencies: dependencies,
          );
          if (confirmed == true) {
            await ref
                .read(projectsControllerProvider(host.id).notifier)
                .removeProject(project.id, approvedDependencies: dependencies);
          }
        } on Object catch (error, stackTrace) {
          _showError(
            context.mounted ? ScaffoldMessenger.of(context) : null,
            'remove the project',
            error,
            stackTrace,
          );
        }
    }
  }

  Future<void> _openWorkspace(
    BuildContext context,
    WidgetRef ref,
    String workspaceId,
  ) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(host.id).future,
      );
      final workspaces = await client.listWorkspaces();
      final workspace = workspaces
          .where((item) => item.id == workspaceId)
          .first;
      if (context.mounted) {
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) =>
                WorkspaceTabsScreen(hostId: host.id, workspace: workspace),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _showError(
        context.mounted ? ScaffoldMessenger.of(context) : null,
        'open the workspace',
        error,
        stackTrace,
      );
    }
  }

  void _showError(
    ScaffoldMessengerState? messenger,
    String action,
    Object error,
    StackTrace stackTrace,
  ) {
    showActionFailure(
      messenger,
      action: action,
      error: error,
      stackTrace: stackTrace,
    );
  }
}

class const _ProjectListTile({
  required final ProjectSummary project,
  required final ValueChanged<_ProjectAction> onAction,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: Icon(
        project.kind == 'folder'
            ? Icons.folder_outlined
            : Icons.account_tree_outlined,
      ),
      title: Text(project.name, overflow: .ellipsis),
      subtitle: Text(
        project.repoPath,
        overflow: .ellipsis,
        style: const TextStyle(fontFamily: AleraTokens.monoFontFamily),
      ),
      trailing: PopupMenuButton<_ProjectAction>(
        tooltip: 'More Actions',
        onSelected: onAction,
        itemBuilder: (_) => const <PopupMenuEntry<_ProjectAction>>[
          PopupMenuItem(value: .rename, child: Text('Rename')),
          PopupMenuItem(value: .setup, child: Text('Project Setup')),
          PopupMenuItem(value: .remove, child: Text('Remove Project')),
        ],
      ),
    );
  }
}

class const _CloneJobCard({
  required final ProjectCloneJob job,
  required final VoidCallback? onCancel,
  required final VoidCallback? onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final progress = job.progressPercent;
    return Card(
      child: Padding(
        padding: AleraTokens.contentPadding,
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(
                  job.status == ProjectCloneJobStatus.completed
                      ? Icons.check_circle_outline
                      : job.status == ProjectCloneJobStatus.failed
                      ? Icons.error_outline
                      : Icons.downloading_outlined,
                  color: job.status == ProjectCloneJobStatus.completed
                      ? AleraTokens.success
                      : job.status == ProjectCloneJobStatus.failed
                      ? AleraTokens.error
                      : AleraTokens.info,
                ),
                const SizedBox(width: AleraTokens.spaceSm),
                Expanded(
                  child: Text(
                    job.message ?? 'Clone job',
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                if (progress != null) Text('$progress%'),
              ],
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            if (job.isActive)
              LinearProgressIndicator(
                value: progress == null ? null : progress / 100,
              ),
            Text(
              job.destinationPath,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                fontFamily: AleraTokens.monoFontFamily,
                color: AleraTokens.foregroundMuted,
              ),
            ),
            if (job.error != null)
              Text(
                job.error!,
                style: const TextStyle(color: AleraTokens.error),
              ),
            if (onCancel != null || onOpen != null)
              Align(
                alignment: Alignment.centerRight,
                child: onCancel != null
                    ? TextButton(
                        onPressed: onCancel,
                        child: const Text('Cancel'),
                      )
                    : TextButton(
                        onPressed: onOpen,
                        child: const Text('Open Workspace'),
                      ),
              ),
          ],
        ),
      ),
    );
  }
}

class const _UnsupportedState() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Center(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Text(
        'Update the Alera runtime to manage projects from mobile.',
        textAlign: .center,
      ),
    ),
  );
}

class const _EmptyProjects() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Center(
    child: Column(
      mainAxisSize: .min,
      children: <Widget>[
        Icon(Icons.create_new_folder_outlined, size: AleraTokens.emptyIcon),
        SizedBox(height: AleraTokens.spaceLg),
        Text('No projects'),
        SizedBox(height: AleraTokens.spaceSm),
        Text('Add a folder or clone a repository'),
      ],
    ),
  );
}

class const _ErrorState({
  required final Object error,
  required final VoidCallback onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          Text(userFacingErrorMessage(error), textAlign: .center),
          const SizedBox(height: AleraTokens.spaceLg),
          FilledButton(onPressed: onRetry, child: const Text('Try Again')),
        ],
      ),
    ),
  );
}
