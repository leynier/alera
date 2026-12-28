part of 'alera_shell_page_test.dart';

/// The first workspace has a terminal, an editor with unsaved text and a chat
/// that is still working. The second one has a terminal.
WorkbenchState _tabQuestionState() {
  final state = _linkedWorkbenchState();
  final terminal = state.tabsFor('workspace-1').single;
  final tabs = <WorkspaceTabRecord>[
    terminal,
    terminal.copyWith(id: 'dirty', title: 'notes.txt'),
    WorkspaceTabRecord(
      id: 'chat',
      workspaceId: 'workspace-1',
      title: 'Fix the build',
      kind: WorkspaceTabKind.agentChat,
      createdAt: terminal.createdAt,
      updatedAt: terminal.updatedAt,
      payload: const <String, Object?>{'chatId': 'chat-1'},
    ),
  ];
  final layout = WorkbenchLayout.single(
    workspaceId: 'workspace-1',
    tabIds: <String>[for (final tab in tabs) tab.id],
  );
  return state.copyWith(
    tabsByWorkspace: <String, List<WorkspaceTabRecord>>{
      ...state.tabsByWorkspace,
      'workspace-1': tabs,
    },
    layoutByWorkspace: <String, WorkbenchLayout>{
      ...state.layoutByWorkspace,
      'workspace-1': layout,
    },
    viewPrefs: _prefsWithPanels(<String, WorkbenchLayout>{
      'workspace-1': layout,
    }),
  );
}

class _UnsavedNotes extends EditorSessionRegistry {
  @override
  bool isDirty(String tabId) => tabId == 'dirty';
}

Finder _chipOf(String title) => find.ancestor(
  of: find.text(title),
  matching: find.byWidgetPredicate(
    (widget) => widget is Draggable<WorkspacePaneTabDragData>,
  ),
);

Future<void> _closeWithChip(WidgetTester tester, String title) async {
  await tester.tap(
    find.descendant(of: _chipOf(title), matching: find.byTooltip('Close Tab')),
  );
  await tester.pumpAndSettle();
}

Future<void> _openTabMenu(WidgetTester tester, String title) async {
  await tester.tap(
    find.descendant(of: _chipOf(title), matching: find.text(title)),
    buttons: kSecondaryMouseButton,
  );
  await tester.pumpAndSettle();
}

typedef _TabQuestion = ({
  String name,
  Future<void> Function(WidgetTester tester) open,
  String answer,

  /// The tab the question is about.
  String tab,
  List<String> closes,
});

final List<_TabQuestion> _tabQuestions = <_TabQuestion>[
  (
    name: 'closing an unsaved editor',
    open: (tester) => _closeWithChip(tester, 'notes.txt'),
    answer: 'Close',
    tab: 'dirty',
    closes: <String>['dirty'],
  ),
  (
    name: 'the shortcut that closes an unsaved editor',
    open: (tester) async {
      await tester.tap(_chipOf('notes.txt'));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(TextField).first);
      await tester.pumpAndSettle();
      await tester.sendKeyDownEvent(.controlLeft);
      await tester.sendKeyDownEvent(.keyW);
      await tester.sendKeyUpEvent(.keyW);
      await tester.sendKeyUpEvent(.controlLeft);
      await tester.pumpAndSettle();
    },
    answer: 'Close',
    tab: 'dirty',
    closes: <String>['dirty'],
  ),
  (
    name: 'closing a working chat',
    open: (tester) => _closeWithChip(tester, 'Fix the build'),
    answer: 'Close',
    tab: 'chat',
    closes: <String>['chat'],
  ),
  (
    name: 'the menu of a terminal tab',
    open: (tester) => _openTabMenu(tester, 'Main terminal'),
    answer: 'Close',
    tab: 'tab-1',
    closes: <String>['tab-1'],
  ),
];

void _registerAleraShellTabQuestionTests() {
  Future<_ShellPumpHarness> pump(WidgetTester tester) => _pumpShell(
    tester,
    state: _tabQuestionState(),
    editorSessionRegistry: _UnsavedNotes(),
    chatRepository: FakeAgentChatRepository()
      ..snapshots.add(
        () =>
            agentChatSnapshotFixture(status: 'running', activeTurnId: 'turn-1'),
      ),
  );

  Future<void> show(
    WidgetTester tester,
    _ShellPumpHarness harness,
    String workspaceId, {
    bool settle = true,
  }) async {
    final state = harness.controller.state;
    await harness.controller.selectWorkspace(
      project: state.projects.single,
      workspace: state
          .workspacesFor('project-1')
          .firstWhere((workspace) => workspace.id == workspaceId),
    );
    await tester.pump();
    if (settle) {
      await tester.pumpAndSettle();
    }
  }

  for (final question in _tabQuestions) {
    group(question.name, () {
      // The question sits on its own route, above everything of the page.
      Finder answer() => find.text(question.answer).hitTestable();

      Future<void> expectClosedWithoutChanges(
        WidgetTester tester,
        _ShellPumpHarness harness, {
        List<String> alreadyClosed = const <String>[],
      }) async {
        final open = answer().evaluate().isNotEmpty;
        if (open) {
          await tester.tap(answer().last);
          await tester.pumpAndSettle();
        }
        expect(harness.runtime.closedTabIds, alreadyClosed);
        expect(open, isFalse, reason: 'the question must close by itself');
      }

      testWidgets('closes nothing after the workspace changes', (tester) async {
        final harness = await pump(tester);
        await question.open(tester);
        expect(answer(), findsOneWidget);
        await show(tester, harness, 'workspace-2');

        await expectClosedWithoutChanges(tester, harness);
      });

      testWidgets('closes nothing after going away and back', (tester) async {
        final harness = await pump(tester);
        await question.open(tester);
        await show(tester, harness, 'workspace-2');
        await show(tester, harness, 'workspace-1');

        await expectClosedWithoutChanges(tester, harness);
      });

      testWidgets('a click just after it closed leaves the page alone', (
        tester,
      ) async {
        final harness = await pump(tester);
        await question.open(tester);
        final center = tester.getCenter(answer());
        await show(tester, harness, 'workspace-2', settle: false);
        await tester.tapAt(center);
        await tester.pumpAndSettle();

        expect(_workbenchFor('workspace-2'), findsOneWidget);
        await expectClosedWithoutChanges(tester, harness);
      });

      testWidgets('goes away with its tab', (tester) async {
        final harness = await pump(tester);
        await question.open(tester);
        await harness.controller.closeWorkspaceTab(
          workspace: harness.controller.state.activeWorkspace!,
          tabId: question.tab,
        );
        await tester.pumpAndSettle();

        await expectClosedWithoutChanges(
          tester,
          harness,
          alreadyClosed: <String>[question.tab],
        );
      });

      testWidgets('still works after another tab opens', (tester) async {
        final harness = await pump(tester);
        await question.open(tester);
        await harness.controller.createTerminalTab(
          harness.controller.state.activeWorkspace!,
        );
        await tester.pumpAndSettle();
        await tester.tap(answer());
        await tester.pumpAndSettle();

        expect(harness.runtime.closedTabIds, question.closes);
      });
    });
  }

  testWidgets('a new title is not given after the workspace changes', (
    tester,
  ) async {
    final harness = await pump(tester);
    await _openTabMenu(tester, 'Main terminal');
    await tester.tap(find.text('Change Title'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'Renamed');
    await show(tester, harness, 'workspace-2');

    final confirm = find.widgetWithText(FilledButton, 'Change Title');
    final open = confirm.evaluate().isNotEmpty;
    if (open) {
      await tester.tap(confirm);
      await tester.pumpAndSettle();
    }
    expect(
      harness.controller.state.tabsFor('workspace-1').first.title,
      'Main terminal',
    );
    expect(open, isFalse, reason: 'the question must close by itself');
  });
}
