import 'package:alera/src/features/error_reporting/application/user_facing_error_message.dart';

import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_segmented_button.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/agent_profiles/domain/agent_profile.dart';
import 'package:alera/src/features/linked_issues/domain/issue_details.dart';
import 'package:alera/src/features/linked_issues/domain/issue_workspace_identity.dart';
import 'package:alera/src/features/linked_issues/presentation/issue_url_field.dart';
import 'package:alera/src/features/projects/domain/preferred_source_branch.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/projects/domain/project_branch_catalog.dart';
import 'package:alera/src/features/projects/domain/project_host_enrollment.dart';
import 'package:alera/src/features/projects/domain/project_selection_order.dart';
import 'package:alera/src/features/projects/presentation/project_host_enrollment_controller.dart';
import 'package:alera/src/features/projects/presentation/project_host_enrollment_notice.dart';
import 'package:alera/src/features/remote_hosts/application/remote_host_selection.dart';
import 'package:alera/src/features/remote_hosts/application/remote_hosts_state.dart';
import 'package:alera/src/features/workbench/domain/remote_workspace.dart';
import 'package:alera/src/features/workbench/domain/background_setup_job.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_creation_result.dart';
import 'package:alera/src/features/workbench/domain/workspace_parent_selection_order.dart';
import 'package:alera/src/features/workbench/presentation/workspace_host_picker.dart';
import 'package:alera/src/features/workbench/domain/terminal_image_paste.dart';
import 'package:alera/src/features/workbench/infra/prompt_workspace_clipboard.dart';
import 'package:alera/src/features/workbench/infra/prompt_workspace_runtime_client.dart';
import 'package:alera/src/features/ai_dictation/presentation/ai_dictation_field_overlay.dart';
import 'package:material_ui/material_ui.dart';
import 'package:uuid/uuid.dart';

part 'prompt_workspace_dialog_branch_loading.dart';
part 'prompt_workspace_dialog_form.dart';
part 'prompt_workspace_dialog_host_enrollment.dart';
part 'prompt_workspace_dialog_agent_launch.dart';
part 'prompt_workspace_dialog_linked_issue.dart';
part 'prompt_workspace_dialog_clipboard.dart';
part 'prompt_workspace_dialog_selection_order.dart';
part 'prompt_workspace_dialog_shell.dart';

enum NewWorkspaceMode { fromPrompt, manual }

class const PromptWorkspaceDialogResult({
  final WorkspaceCreationResult? creation,
  final String? agentTabId,
});

class const PromptWorkspaceDialog({
  super.key,
  required final List<Project> projects,
  required final List<AgentProfile> agentProfiles,
  required final Future<List<String>> Function(Project project) loadBranches,
  final Future<ProjectBranchCatalog> Function(Project project, String? hostId)?
  loadHostBranchCatalog,
  required final Future<bool> Function(Project project, String branchName)
  checkBranchExists,
  required final Set<String> Function(Project project) workspaceBranches,
  required final List<Workspace> parentWorkspaces,
  required final Future<GeneratedWorkspaceIdentity> Function({
    required String operationId,
    required String projectId,
    required String prompt,
    required bool autoAssignSection,
  })
  generateIdentity,
  required final Future<void> Function(String operationId) cancelGeneration,
  required final Future<WorkspaceCreationResult> Function({
    required Project project,
    required String sourceBranch,
    required String newBranchName,
    required String name,
    String? parentWorkspaceId,
    String? hostId,
    String? issueUrl,
  })
  createWorkspace,
  required final Future<AgentProfileLaunchResult> Function({
    required String workspaceId,
    required String profileId,
    required String prompt,
    required String clientMutationId,
    required bool requireIdempotency,
  })
  launchAgent,
  required final Future<bool> Function() supportsIdempotentAgentLaunch,
  final PromptWorkspaceClipboard clipboard =
      const NativePromptWorkspaceClipboard(),
  final Project? initialProject,
  final String? defaultAgentProfileId,
  final List<RemoteHostView> hosts = const <RemoteHostView>[],
  final bool supportsRemoteSshWorkspaces = true,
  final VoidCallback? onAddHost,
  final ValueChanged<String>? onOpenHost,
  final VoidCallback? onOpenRemoteHosts,

  /// Owned by the caller and shared with [manualForm]. Null means the runtime
  /// cannot put a project on more hosts.
  final ProjectHostEnrollmentController? hostEnrollment,
  final Future<void> Function({
    required WorkspaceCreationResult creation,
    required String agentTabId,
  })?
  onCreateAnother,
  final Future<void>? Function(PromptWorkspaceCreateRequest request)?
  enqueuePrompt,
  final String? initialPrompt,
  final Future<String?> Function(Project project)? loadPreferredSourceBranch,
  final String? initialSourceBranch,
  final String? initialParentWorkspaceId,
  final String? initialHostId,
  final bool initialUseProjectCheckout = true,
  final String? initialIssueUrl,
  final Future<IssueDetails> Function(String url)? fetchIssue,
  final String? initialError,
  final NewWorkspaceMode initialMode = .fromPrompt,
  final Widget? manualForm,
  final bool hasWorkspaceSections = false,
  final bool initialAutoAssignSection = true,
  final Future<void> Function(String workspaceId, String sectionId)?
  assignSection,
}) extends StatefulWidget {
  @override
  State<PromptWorkspaceDialog> createState() => _PromptWorkspaceDialogState();
}

class _PromptWorkspaceDialogState extends State<PromptWorkspaceDialog> {
  final TextEditingController _promptController = TextEditingController();
  final FocusNode _promptFocusNode = FocusNode();
  final TextEditingController _issueUrlController = TextEditingController();
  String? _promptFromIssue;
  NewWorkspaceMode _mode = .fromPrompt;
  Project? _project;
  AgentProfile? _profile;
  List<String> _branches = const <String>[];
  String? _sourceBranch;
  String? _selectedParentWorkspaceId;
  String? _selectedHostId;
  int _branchLoadGeneration = 0;
  bool _branchesAwaitHostEnrollment = false;
  bool _loadingBranches = false;
  bool _working = false;
  String? _phase;
  String? _error;
  WorkspaceCreationResult? _created;
  String? _activeOperationId;
  String? _agentLaunchMutationId;
  bool? _originalAgentLaunchWasIdempotent;
  bool _createAnother = false;
  bool _autoAssignSection = true;
  bool _useProjectCheckout = false;
  late final ProjectHostEnrollmentController _hostEnrollment =
      (widget.hostEnrollment ?? ProjectHostEnrollmentController(null))
        ..addListener(_onHostEnrollmentChanged);

  bool get _autoAssignSectionEffective =>
      widget.hasWorkspaceSections && _autoAssignSection;

  @override
  void initState() {
    super.initState();
    _autoAssignSection = widget.initialAutoAssignSection;
    _useProjectCheckout =
        widget.enqueuePrompt != null && widget.initialUseProjectCheckout;
    _mode = widget.initialMode;
    _project = _initialProject();
    _selectedParentWorkspaceId = widget.initialParentWorkspaceId;
    _selectedHostId = initialWorkspaceHostId(
      project: _project,
      requested: widget.initialHostId,
    );
    _profile = _defaultAgentProfile();
    _error = widget.initialError;
    _issueUrlController.text = widget.initialIssueUrl ?? '';
    final initialPrompt = widget.initialPrompt;
    if (initialPrompt != null && initialPrompt.isNotEmpty) {
      _promptController.text = initialPrompt;
    }
    final project = _project;
    if (project != null && !_useProjectCheckout) {
      unawaited(_loadBranches(project));
    }
  }

  @override
  void didUpdateWidget(covariant PromptWorkspaceDialog oldWidget) {
    super.didUpdateWidget(oldWidget);
    _fallBackWhenHostRemoved(oldWidget.hosts);
  }

  @override
  void dispose() {
    _promptController.dispose();
    _promptFocusNode.dispose();
    _issueUrlController.dispose();
    _hostEnrollment.removeListener(_onHostEnrollmentChanged);
    if (widget.hostEnrollment == null) _hostEnrollment.dispose();
    super.dispose();
  }

  void _update(VoidCallback update) => setState(update);

  AgentProfile? _defaultAgentProfile() {
    final defaultId = widget.defaultAgentProfileId;
    if (defaultId != null) {
      for (final profile in widget.agentProfiles) {
        if (profile.id == defaultId) {
          return profile;
        }
      }
    }
    return widget.agentProfiles.firstOrNull;
  }

  Project? _initialProject() {
    final preferred = widget.initialProject;
    if (preferred != null) {
      for (final project in _orderedProjects) {
        if (project.id == preferred.id) {
          return project;
        }
      }
    }
    return _orderedProjects.firstOrNull;
  }

  String _parentWorkspaceLabel(Workspace workspace) {
    Project? project;
    for (final candidate in _orderedProjects) {
      if (candidate.id == workspace.projectId) {
        project = candidate;
        break;
      }
    }
    final branch = workspace.branch?.trim();
    final suffix = branch == null || branch.isEmpty ? '' : ' - $branch';
    return '${project?.name ?? workspace.projectId} / ${workspace.name}$suffix';
  }

  void _selectProject(Project project) {
    _update(() {
      _project = project;
      _selectedParentWorkspaceId = null;
      _sourceBranch = null;
      if (project.isRemoteOnly && !project.isOnHost(_selectedHostId)) {
        _selectedHostId = initialWorkspaceHostId(
          project: project,
          requested: null,
        );
      }
      if (!project.isGitRepository && widget.enqueuePrompt != null) {
        _useProjectCheckout = true;
      }
    });
    if (!_useProjectCheckout) unawaited(_loadBranches(project));
  }

  Future<void> _submit() async {
    if (!_canSubmit) {
      return;
    }
    final project = _project;
    final profile = _profile;
    final sourceBranch = _sourceBranch ?? '';
    final prompt = _promptController.text.trim();
    if (project == null ||
        profile == null ||
        (!_useProjectCheckout && sourceBranch.isEmpty) ||
        prompt.isEmpty) {
      setState(
        () =>
            _error = 'Complete the prompt, project, branch, and agent profile.',
      );
      return;
    }
    final hostError = remoteHostSelectionError(
      hostId: _selectedHostId,
      hosts: widget.hosts,
      supportsRemoteSshWorkspaces: widget.supportsRemoteSshWorkspaces,
    );
    if (hostError != null) {
      setState(() => _error = hostError);
      return;
    }
    final enqueue = widget.enqueuePrompt;
    if (enqueue != null) {
      final done = enqueue(
        PromptWorkspaceCreateRequest(
          useProjectCheckout: _useProjectCheckout,
          project: project,
          prompt: prompt,
          profileId: profile.id,
          sourceBranch: sourceBranch,
          parentWorkspaceId: _selectedParentWorkspaceId,
          hostId: _selectedHostId,
          issueUrl: _linkedIssueUrl(),
          autoAssignSection: _autoAssignSectionEffective,
        ),
      );
      if (done == null) {
        return;
      }
      if (_createAnother) {
        setState(() {
          _working = true;
          _error = null;
        });
        try {
          await done;
          if (!mounted) {
            return;
          }
          _promptController.clear();
          _issueUrlController.clear();
          setState(() {
            _working = false;
            _error = null;
            _created = null;
          });
        } catch (error) {
          if (mounted) {
            setState(() {
              _working = false;
              _error = userFacingExceptionMessage(error);
            });
          }
        }
      } else {
        done.ignore();
        Navigator.of(context).pop();
      }
      return;
    }
    setState(() {
      _working = true;
      _error = null;
      _phase = 'Generating workspace identity';
    });
    _agentLaunchMutationId = null;
    _originalAgentLaunchWasIdempotent = null;
    try {
      WorkspaceCreationResult? creation;
      Object? collisionError;
      for (var attempt = 0; attempt < 2; attempt++) {
        final identityPrompt = attempt == 0
            ? prompt
            : '$prompt\n\nThe previous generated workspace identity was unavailable. Generate a different workspace name and branch.';
        final operationId = const Uuid().v4();
        _activeOperationId = operationId;
        final GeneratedWorkspaceIdentity identity;
        try {
          identity = await widget.generateIdentity(
            operationId: operationId,
            projectId: project.id,
            prompt: identityPrompt,
            autoAssignSection: _autoAssignSectionEffective,
          );
        } finally {
          if (_activeOperationId == operationId) {
            _activeOperationId = null;
          }
        }
        if (!mounted) {
          return;
        }
        setState(() => _phase = 'Checking generated branch');
        final catalog = await widget.loadHostBranchCatalog?.call(
          project,
          _selectedHostId,
        );
        final collision = catalog != null
            ? catalog.localBranches.contains(identity.branchName)
            : widget.workspaceBranches(project).contains(identity.branchName) ||
                  await widget.checkBranchExists(project, identity.branchName);
        if (collision) {
          collisionError = StateError(
            'The generated branch "${identity.branchName}" already exists.',
          );
          continue;
        }
        setState(() => _phase = 'Creating workspace');
        try {
          creation = await widget.createWorkspace(
            project: project,
            sourceBranch: sourceBranch,
            newBranchName: identity.branchName,
            name: identity.workspaceName,
            parentWorkspaceId: _selectedParentWorkspaceId,
            hostId: _selectedHostId,
            issueUrl: _linkedIssueUrl(),
          );
          final sectionId = _autoAssignSectionEffective
              ? identity.sectionId
              : null;
          final assignSection = widget.assignSection;
          if (sectionId != null && assignSection != null) {
            try {
              await assignSection(creation.workspace.id, sectionId);
            } catch (_) {
              // Section assignment is best-effort: the workspace itself was
              // already created, so a failure must not fail the flow.
            }
          }
          break;
        } catch (error) {
          if (attempt == 0 && _looksLikeCollision(error)) {
            collisionError = error;
            continue;
          }
          rethrow;
        }
      }
      if (creation == null) {
        throw collisionError ??
            StateError(
              'AI Assist could not generate an available workspace identity.',
            );
      }
      _created = creation;
      if (!mounted) {
        return;
      }
      setState(() => _phase = 'Starting agent');
      final clientMutationId = _agentLaunchMutationId ??= const Uuid().v4();
      // The first request uses the capability-specific verb. If the runtime
      // explicitly falls back to an old host, the result (or wrapped failure)
      // changes this to false before a retry can be offered.
      _originalAgentLaunchWasIdempotent ??= true;
      final launch = await widget.launchAgent(
        workspaceId: creation.workspace.id,
        profileId: profile.id,
        prompt: prompt,
        clientMutationId: clientMutationId,
        requireIdempotency: false,
      );
      _originalAgentLaunchWasIdempotent = launch.idempotent;
      if (mounted) {
        await _finishCreation(creation, launch.tabId);
      }
    } catch (error) {
      if (error is NonIdempotentAgentLaunchFailure) {
        _originalAgentLaunchWasIdempotent = false;
      }
      if (mounted) {
        setState(() {
          _working = false;
          _phase = null;
          _error = userFacingExceptionMessage(error);
        });
      }
    }
  }

  bool _looksLikeCollision(Object error) {
    final message = error.toString().toLowerCase();
    return message.contains('already exists') ||
        message.contains('workspace for branch');
  }

  void _selectMode(NewWorkspaceMode mode) {
    setState(() => _mode = mode);
  }

  @override
  Widget build(BuildContext context) {
    return _buildShell(Theme.of(context));
  }
}

extension<T> on List<T> {
  T? get firstOrNull => isEmpty ? null : first;
}
