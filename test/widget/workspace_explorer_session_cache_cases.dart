part of 'workspace_explorer_test.dart';

void _registerWorkspaceExplorerSessionCacheTests() {
  testWidgets(
    'keeps expanded folders after leaving and returning to Explorer',
    (tester) async {
      final service = _FakeWorkspaceFileService()
        ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
          _directory('src', hasChildrenHint: true),
          _file('readme.md'),
        ]
        ..childrenByDirectory['src'] = <native.WorkspaceFileEntry>[
          _file('src/main.dart'),
        ];
      final harnessKey = GlobalKey<_ExplorerVisibilityHarnessState>();

      await tester.pumpWidget(
        _withWorkspaceFiles(
          service,
          child: MaterialApp(
            home: Scaffold(
              body: SizedBox(
                width: 320,
                height: 480,
                child: _ExplorerVisibilityHarness(
                  key: harnessKey,
                  workspace: _workspace(),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('main.dart'), findsOneWidget);

      harnessKey.currentState!.hideExplorer();
      await tester.pumpAndSettle();
      expect(find.text('src'), findsNothing);

      harnessKey.currentState!.showExplorer();
      await tester.pumpAndSettle();
      expect(find.text('main.dart'), findsOneWidget);
    },
  );

  testWidgets('keeps scroll offset after leaving and returning to Explorer', (
    tester,
  ) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        for (var i = 0; i < 40; i++) _file('file-$i.dart'),
      ];
    final harnessKey = GlobalKey<_ExplorerVisibilityHarnessState>();

    await tester.pumpWidget(
      _withWorkspaceFiles(
        service,
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 320,
              height: 240,
              child: _ExplorerVisibilityHarness(
                key: harnessKey,
                workspace: _workspace(),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final listFinder = find.byWidgetPredicate(
      (widget) => widget is Scrollable && widget.axis == Axis.vertical,
    );
    expect(listFinder, findsOneWidget);
    await tester.drag(listFinder, const Offset(0, -400));
    await tester.pumpAndSettle();
    final scrolled = tester.state<ScrollableState>(listFinder).position.pixels;
    expect(scrolled, greaterThan(50));

    harnessKey.currentState!.hideExplorer();
    await tester.pumpAndSettle();
    expect(listFinder, findsNothing);

    harnessKey.currentState!.showExplorer();
    await tester.pumpAndSettle();
    final restored = tester.state<ScrollableState>(listFinder).position.pixels;
    expect(restored, closeTo(scrolled, 1));
  });

  testWidgets('restores many open folders with one projection per depth', (
    tester,
  ) async {
    tester.view
      ..physicalSize = const Size(400, 2000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const folders = 12;
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        for (var i = 0; i < folders; i++)
          _directory('d$i', hasChildrenHint: true),
      ];
    for (var i = 0; i < folders; i++) {
      service.childrenByDirectory['d$i'] = <native.WorkspaceFileEntry>[
        _directory('d$i/in', hasChildrenHint: true),
      ];
      service.childrenByDirectory['d$i/in'] = <native.WorkspaceFileEntry>[
        _file('d$i/in/leaf-$i.txt'),
      ];
    }
    // One folder that cannot be read does not close the others.
    service.failingListChildrenCalls.add(
      const _ListChildrenCall(relativePath: 'd3', hideIgnored: true),
    );
    final sessions = WorkspaceExplorerSessionStore()
      ..save(
        _workspace().id,
        WorkspaceExplorerSession(
          expandedRelativePaths: <String>{
            // d1 itself was closed, with an open folder in it.
            for (var i = 0; i < folders; i++) ...[if (i != 1) 'd$i', 'd$i/in'],
            'gone/in',
          },
          scrollOffset: 0,
        ),
      );

    await tester.pumpWidget(
      _withWorkspaceFiles(
        service,
        sessionStore: sessions,
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 320,
              height: 2000,
              child: _ExplorerVisibilityHarness(workspace: _workspace()),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    for (var i = 0; i < folders; i++) {
      expect(
        find.text('leaf-$i.txt'),
        i == 1 || i == 3 ? findsNothing : findsOneWidget,
      );
    }
    // The root, the folders in it, and the folders in those.
    expect(service.projectionCallCount, 3);
    expect(
      service.listChildrenCalls.map((call) => call.relativePath),
      unorderedEquals(<String>[
        '',
        for (var i = 0; i < folders; i++) ...['d$i', if (i != 3) 'd$i/in'],
      ]),
    );

    await tester.tap(find.text('d1'));
    await tester.pumpAndSettle();
    expect(find.text('leaf-1.txt'), findsOneWidget);
  });
}
