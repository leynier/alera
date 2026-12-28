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

  testWidgets('a refused row action shows the reason and no success', (
    tester,
  ) async {
    final toasts = <AleraToastData>[];
    final subscription = AleraToast.stream.listen(toasts.add);
    addTearDown(subscription.cancel);
    const reason = 'More than one file is shown as "bad\u{FFFD}.txt".';
    final backend = FakeGitBackend()
      ..stageError = const GitConflictException(reason)
      ..discardError = const GitConflictException(reason)
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'bad\u{FFFD}.txt',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );
    await _pumpPanel(tester, backend: backend, viewMode: .flat);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').last);
    await tester.pumpAndSettle();
    expect(toasts.map((toast) => (toast.message, toast.tone)), [
      (reason, AleraToastTone.error),
    ]);

    await tester.tap(find.byTooltip('Discard').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();
    expect(toasts.map((toast) => (toast.message, toast.tone)), [
      (reason, AleraToastTone.error),
      (reason, AleraToastTone.error),
    ]);
    expect(
      backend.calls.where((call) => call.method == 'discard'),
      hasLength(1),
    );
  });

  testWidgets('a refused file does not stop the other filtered files', (
    tester,
  ) async {
    final toasts = <AleraToastData>[];
    final subscription = AleraToast.stream.listen(toasts.add);
    addTearDown(subscription.cancel);
    final backend = _RefusingGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'a\u{FFFD}_visible.txt',
            area: .untracked,
            status: .untracked,
          ),
          GitChangeEntry(
            path: 'visible.txt',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );
    await _pumpPanel(tester, backend: backend, viewMode: .flat);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Search Files'));
    await tester.pumpAndSettle();
    await tester.enterText(_filterField(), 'visible');
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').first);
    await tester.pumpAndSettle();

    expect(scopes(backend, 'stageArea'), <(GitChangeArea, String?)>[
      (.untracked, 'a\u{FFFD}_visible.txt'),
      (.untracked, 'visible.txt'),
    ]);
    expect(toasts.map((toast) => (toast.message, toast.tone)), [
      ('Refused a\u{FFFD}_visible.txt', AleraToastTone.error),
    ]);
  });
}

class _RefusingGitBackend extends FakeGitBackend {
  @override
  Future<void> stageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) async {
    await super.stageArea(path: path, area: area, filePath: filePath);
    if (filePath?.contains('\u{FFFD}') ?? false) {
      throw GitConflictException('Refused $filePath');
    }
  }
}
