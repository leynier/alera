part of 'workspace_git_diff_panel_test.dart';

const _filteredStatus = GitStatusResult(
  entries: <GitChangeEntry>[
    GitChangeEntry(path: 'lib/hidden.dart', area: .unstaged, status: .modified),
    GitChangeEntry(
      path: 'lib/visible.dart',
      area: .unstaged,
      status: .modified,
    ),
    GitChangeEntry(
      path: 'lib/visible_new.dart',
      oldPath: 'lib/before.dart',
      area: .unstaged,
      status: .renamed,
    ),
    GitChangeEntry(
      path: 'lib/hidden_notes.txt',
      area: .untracked,
      status: .untracked,
    ),
    GitChangeEntry(
      path: 'lib/visible_notes.txt',
      area: .untracked,
      status: .untracked,
    ),
  ],
);

void _registerWorkspaceGitDiffPanelFilteredActionTests() {
  Future<FakeGitBackend> pumpFiltered(
    WidgetTester tester, {
    GitStatusResult status = _filteredStatus,
    GitDiffViewMode viewMode = .flat,
    GitDiffGroupMode groupMode = .byArea,
  }) async {
    final backend = FakeGitBackend()..gitStatusResult = status;
    await _pumpPanel(
      tester,
      backend: backend,
      viewMode: viewMode,
      groupMode: groupMode,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Search Files'));
    await tester.pumpAndSettle();
    await tester.enterText(_filterField(), 'visible');
    await tester.pumpAndSettle();
    return backend;
  }

  Future<void> discardAt(WidgetTester tester, int index) async {
    await tester.tap(find.byTooltip('Discard').at(index));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Files hidden by the filter are kept.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();
  }

  List<(GitChangeArea, String?)> scopes(FakeGitBackend backend, String method) {
    return <(GitChangeArea, String?)>[
      for (final call in backend.calls)
        if (call.method == method)
          (
            call.args['area']! as GitChangeArea,
            call.args['filePath'] as String?,
          ),
    ];
  }

  testWidgets('filtered section discard keeps files hidden by the filter', (
    tester,
  ) async {
    final backend = await pumpFiltered(tester);

    await discardAt(tester, 0);

    expect(scopes(backend, 'discardArea'), <(GitChangeArea, String?)>[
      (.unstaged, 'lib/visible.dart'),
      (.unstaged, 'lib/before.dart'),
      (.unstaged, 'lib/visible_new.dart'),
    ]);
    expect(backend.calls.where((call) => call.method == 'discard'), isEmpty);
  });

  testWidgets('filtered folder discard keeps files hidden by the filter', (
    tester,
  ) async {
    final backend = await pumpFiltered(tester, viewMode: .tree);

    await discardAt(tester, 1);

    expect(scopes(backend, 'discardArea'), <(GitChangeArea, String?)>[
      (.unstaged, 'lib/visible.dart'),
      (.unstaged, 'lib/before.dart'),
      (.unstaged, 'lib/visible_new.dart'),
    ]);
  });

  testWidgets('filtered unified discard keeps files hidden by the filter', (
    tester,
  ) async {
    final backend = await pumpFiltered(tester, groupMode: .unified);

    await discardAt(tester, 0);

    expect(scopes(backend, 'discardArea'), <(GitChangeArea, String?)>[
      (.unstaged, 'lib/visible.dart'),
      (.unstaged, 'lib/before.dart'),
      (.unstaged, 'lib/visible_new.dart'),
      (.untracked, 'lib/visible_notes.txt'),
    ]);
    expect(backend.calls.where((call) => call.method == 'discard'), isEmpty);
  });

  testWidgets('filtered section stage and unstage skip hidden files', (
    tester,
  ) async {
    final backend = await pumpFiltered(
      tester,
      status: const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/hidden_staged.dart',
            area: .staged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'lib/visible_staged.dart',
            area: .staged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'lib/hidden.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      ),
    );

    await tester.tap(find.byTooltip('Unstage').first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Stage').first);
    await tester.pumpAndSettle();

    expect(scopes(backend, 'unstageArea'), <(GitChangeArea, String?)>[
      (.staged, 'lib/visible_staged.dart'),
    ]);
    expect(scopes(backend, 'stageArea'), <(GitChangeArea, String?)>[
      (.unstaged, 'lib/visible.dart'),
    ]);
  });
}
