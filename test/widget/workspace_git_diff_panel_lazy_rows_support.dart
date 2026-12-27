part of 'workspace_git_diff_panel_lazy_rows_test.dart';

const _dirtyInside = GitSubmoduleStatus(
  commitChanged: false,
  trackedChanges: true,
  untrackedChanges: false,
  inspectable: true,
);

final Finder _message = find.byKey(
  const ValueKey<String>('source-control-message-field'),
);

GitChangeEntry _file(
  String path, {
  GitChangeArea area = .unstaged,
  int added = 3,
  GitSubmoduleStatus? submodule,
}) => GitChangeEntry(
  path: path,
  area: area,
  status: .modified,
  added: added,
  submodule: submodule,
);

List<GitChangeEntry> _files(int count, {int added = 3}) => <GitChangeEntry>[
  for (var i = 0; i < count; i++)
    _file(
      'src/dir_${i ~/ 1000}/file_${i.toString().padLeft(4, '0')}.dart',
      added: added,
    ),
];

/// The same files, a third of them also staged.
List<GitChangeEntry> _mixed(List<GitChangeEntry> entries) => <GitChangeEntry>[
  for (final (index, entry) in entries.indexed) ...<GitChangeEntry>[
    entry,
    if (index % 3 == 0) _file(entry.path, area: .staged),
  ],
];

/// Every row of a file or a folder has exactly one [AleraFileIcon].
int get _mountedRows =>
    find.byType(AleraFileIcon, skipOffstage: false).evaluate().length;

Future<int> _countBuiltRows(Future<void> Function() body) async {
  var count = 0;
  debugOnRebuildDirtyWidget = (element, _) {
    if (element.widget is AleraFileIcon) {
      count += 1;
    }
  };
  try {
    await body();
  } finally {
    debugOnRebuildDirtyWidget = null;
  }
  return count;
}

Finder _row(String file, GitDiffViewMode viewMode) =>
    viewMode == GitDiffViewMode.tree
    ? find.text(file)
    : find.textContaining(file);

Finder _action(String file, String tooltip, GitDiffViewMode viewMode) {
  final y = find
      .ancestor(of: _row(file, viewMode), matching: find.byType(Row))
      .at(1);
  return find.descendant(of: y, matching: find.byTooltip(tooltip));
}

String? get _focusedFile {
  final context = FocusManager.instance.primaryFocus?.context;
  String? file;
  context?.visitAncestorElements((ancestor) {
    final paths = <String>[];
    void visit(Element element) {
      if (element.widget case Text(:final data?) when data.endsWith('.dart')) {
        paths.add(data.split('/').last);
      }
      element.visitChildren(visit);
    }

    visit(ancestor);
    if (paths.length == 1) {
      file = paths.single;
    }
    return paths.isEmpty;
  });
  return file;
}

Future<void> _tab(WidgetTester tester) async {
  await tester.sendKeyEvent(LogicalKeyboardKey.tab);
  await tester.pumpAndSettle();
}

Future<void> _confirmDiscard(WidgetTester tester) async {
  await tester.tap(
    find.descendant(
      of: find.byType(AleraConfirmDialog),
      matching: find.text('Discard'),
    ),
  );
  await tester.pumpAndSettle();
}

void _expectFocusOnScreen(WidgetTester tester, _Panel panel) {
  final list = tester.getRect(panel.list);
  final focus = FocusManager.instance.primaryFocus!.rect;
  expect(focus.top, greaterThanOrEqualTo(list.top - 0.5));
  expect(focus.bottom, lessThanOrEqualTo(list.bottom + 0.5));
}

/// Presses every action button on screen and checks that Git gets the file
/// drawn on the same line, in the area of its section.
Future<void> _expectActionsHitTheirFile(
  WidgetTester tester,
  _Panel panel,
  GitDiffViewMode viewMode,
) async {
  final list = tester.getRect(panel.list).deflate(20);
  final rows = <(String, Offset)>[
    for (final element in find.textContaining('.dart').evaluate())
      if ((element.widget as Text).data case final data?)
        (
          data.split('/').last,
          tester.getCenter(find.byElementPredicate((e) => e == element)),
        ),
  ].where((row) => list.contains(row.$2)).toList();
  expect(rows, isNotEmpty);
  for (final (file, center) in rows) {
    for (final tooltip in <String>['Stage', 'Unstage', 'Discard']) {
      final buttons = find
          .byTooltip(tooltip)
          .evaluate()
          .map((e) => tester.getCenter(find.byElementPredicate((x) => x == e)))
          .where((button) => (button.dy - center.dy).abs() < 1);
      if (buttons.isEmpty) {
        continue;
      }
      panel.backend.calls.clear();
      await tester.tapAt(buttons.single);
      await tester.pumpAndSettle();
      if (tooltip == 'Discard') {
        expect(find.textContaining('$file".'), findsOneWidget);
        await _confirmDiscard(tester);
      }
      expect(
        panel.calls(tooltip.toLowerCase()).single['filePath'],
        endsWith('/$file'),
      );
    }
  }
}

class _Panel(
  final FakeGitBackend backend,
  final FakeSourceControlWatcher _watcher,
) {
  /// The changes list, not the panel around it.
  final Finder list = find
      .descendant(
        of: find.byType(SliverFillRemaining),
        matching: find.byWidgetPredicate(
          (widget) => widget is Scrollable && widget.axisDirection == .down,
        ),
      )
      .first;

  ScrollPosition get position {
    final element = list.evaluate().single as StatefulElement;
    return (element.state as ScrollableState).position;
  }

  List<Map<String, Object?>> calls(String method) => <Map<String, Object?>>[
    for (final call in backend.calls)
      if (call.method == method) call.args,
  ];

  /// A change the file watcher reports, so the panel is never busy.
  void reportChange(List<GitChangeEntry> entries) {
    backend.gitStatusResult = GitStatusResult(entries: entries);
    _watcher.emitChange();
  }

  Future<void> refresh(
    WidgetTester tester,
    List<GitChangeEntry> entries,
  ) async {
    reportChange(entries);
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }
}

Future<_Panel> _pump(
  WidgetTester tester, {
  required List<GitChangeEntry> entries,
  List<GitChangeEntry> submodule = const <GitChangeEntry>[],
  GitDiffViewMode viewMode = GitDiffViewMode.flat,
  FakeGitBackend? gitBackend,
}) async {
  final backend = (gitBackend ?? FakeGitBackend())
    ..gitRepositoryStateResult = const GitRepositoryState(
      branch: 'main',
      upstream: 'origin/main',
    )
    ..gitStatusResult = GitStatusResult(entries: entries)
    ..gitSubmoduleStatusResult = GitStatusResult(entries: submodule);
  final watcher = FakeSourceControlWatcher();
  final now = DateTime.utc(2026);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(watcher),
        settingsControllerProvider.overrideWith(_DefaultSettings.new),
      ],
      child: MaterialApp(
        theme: aleraDarkTheme,
        home: Scaffold(
          body: SizedBox(
            width: 420,
            height: 560,
            child: WorkspaceGitDiffPanel(
              workspace: Workspace(
                id: 'workspace',
                projectId: 'project',
                name: 'Main',
                path: '/project',
                createdAt: now,
                updatedAt: now,
                kind: .main,
                status: .active,
              ),
              sourceControlScope: const WorkspaceSourceControlScope(
                workspaceId: 'workspace',
                workspacePath: '/project',
                path: '/project',
              ),
              viewMode: viewMode,
              onViewModeChanged: (_) {},
              groupMode: .byArea,
              onGroupModeChanged: (_) {},
              onOpenGitDiff: ({
                area,
                relativePath,
                gitDiffRoot,
                required scope,
                bool preview = false,
                bool oppositePanel = false,
              }) async {},
              onOpenGitCommitDiff: ({
                relativePath,
                oldPath,
                required scope,
                gitDiffRoot,
                required commitOid,
                parentOid,
                required compareRef,
                subject,
                message,
                bool preview = false,
                bool oppositePanel = false,
              }) async {},
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return _Panel(backend, watcher);
}

class _DefaultSettings extends SettingsController {
  @override
  AleraSettings build() => AleraSettings.defaults;
}
