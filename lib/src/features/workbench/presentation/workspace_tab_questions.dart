import 'package:alera/src/app/providers.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/subject_bound_questions.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_close_confirmation.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

/// Holds the questions about open tabs, such as closing one with unsaved work.
///
/// The shell stays mounted whatever workspace it shows, so it says here which
/// workspace is on the screen and which tabs that workspace has.
class const WorkspaceTabQuestions({
  super.key,
  required final String? workspaceId,
  required final List<WorkspaceTabRecord> tabs,
  required final Widget child,
}) extends StatefulWidget {
  bool _shows(Iterable<WorkspaceTabRecord> asked) => asked.every(
    (tab) =>
        tab.workspaceId == workspaceId &&
        tabs.any((shown) => shown.id == tab.id),
  );

  @override
  State<WorkspaceTabQuestions> createState() => _WorkspaceTabQuestionsState();
}

class _WorkspaceTabQuestionsState extends State<WorkspaceTabQuestions>
    with SubjectBoundQuestions<WorkspaceTabQuestions> {
  @override
  Object questionSubject(WorkspaceTabQuestions widget) => (widget.workspaceId,);

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Returns the answer of the one dialog or menu that [ask] opens about [tabs].
///
/// The question closes, and the answer is null, when their workspace leaves the
/// screen or one of them closes. Nothing opens when that happened already.
Future<T?> askAboutWorkspaceTabs<T>(
  BuildContext context,
  Iterable<WorkspaceTabRecord> tabs,
  Future<T?> Function() ask,
) async {
  final questions = context
      .findAncestorStateOfType<_WorkspaceTabQuestionsState>();
  if (questions == null || !questions.widget._shows(tabs)) {
    return null;
  }
  return questions.askAboutSubject(ask, about: (widget) => widget._shows(tabs));
}

/// Asks before closing [tabs] would lose unsaved edits or stop a working chat.
Future<bool> confirmCloseWorkspaceTabs(
  BuildContext context,
  WidgetRef ref,
  List<WorkspaceTabRecord> tabs,
) async {
  final registry = ref.read(editorSessionRegistryProvider);
  final dirty = <WorkspaceTabRecord>[
    for (final tab in tabs)
      if (registry.isDirty(tab.id)) tab,
  ];
  if (dirty.isNotEmpty) {
    final confirmed = await askAboutWorkspaceTabs(
      context,
      dirty,
      () => showDialog<bool>(
        context: context,
        builder: (context) => AleraConfirmDialog(
          title: dirty.length == 1
              ? 'Close Unsaved Editor?'
              : 'Close Unsaved Editors?',
          message: dirty.length == 1
              ? '${dirty.first.title} has unsaved changes.'
              : '${dirty.length} editor tabs have unsaved changes.',
          confirmLabel: 'Close',
          destructive: true,
        ),
      ),
    );
    if (confirmed != true) return false;
  }
  if (!context.mounted) return false;
  return confirmCloseAgentChatTabs(context, ref, tabs);
}
