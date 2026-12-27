part of 'workspace_git_diff_panel_lazy_rows_test.dart';

/// Keeps the panel busy for some frames, as a real Git command does.
class _SlowGitBackend extends FakeGitBackend {
  static const Duration duration = Duration(milliseconds: 200);

  @override
  Future<void> stage({required String path, String? filePath}) async {
    await super.stage(path: path, filePath: filePath);
    await Future<void>.delayed(duration);
  }
}

void _registerRowFocusTests() {
  for (final viewMode in GitDiffViewMode.values) {
    final view = viewMode.name;

    for (final slow in <bool>[false, true]) {
      testWidgets(
        'Enter on Stage goes on to the next $view file, ${slow ? 'slow' : 'fast'} git',
        (tester) async {
          final panel = await _pump(
            tester,
            viewMode: viewMode,
            entries: _files(30),
            gitBackend: slow ? _SlowGitBackend() : null,
          );
          await _tabTo(tester, 'file_0003.dart', 'Stage', viewMode);
          for (var i = 3; i < 7; i++) {
            panel.backend.gitStatusResult = GitStatusResult(
              entries: _files(30).skip(i + 1).toList(),
            );
            await tester.sendKeyEvent(LogicalKeyboardKey.enter);
            await tester.pump();
            if (slow) {
              await tester.pump(const Duration(milliseconds: 50));
              // Git is busy: a second Enter must not reach another button.
              await tester.sendKeyEvent(LogicalKeyboardKey.enter);
              await tester.pump(_SlowGitBackend.duration);
            }
            await tester.pumpAndSettle();
            expect(_focusedButton, ('file_000${i + 1}.dart', 'Stage'));
          }
          expect(panel.calls('stage').map((call) => call['filePath']), <String>[
            for (var i = 3; i < 7; i++) 'src/dir_0/file_000$i.dart',
          ]);
          expect(find.byType(AleraConfirmDialog), findsNothing);
        },
      );
    }

    for (final action in <String>['Stage', 'Discard']) {
      testWidgets('$action moves on when a refresh removes its $view file', (
        tester,
      ) async {
        final panel = await _pump(
          tester,
          viewMode: viewMode,
          entries: _files(30),
        );
        await _tabTo(tester, 'file_0003.dart', action, viewMode);
        await panel.refresh(tester, _without(_files(30), <int>[3, 4]));
        expect(_focusedButton, ('file_0005.dart', action));

        // The last row has no row after it.
        await _focusButton(tester, 'file_0005.dart', action, viewMode);
        await panel.refresh(tester, _files(5));
        await _expectRestingFocus(tester, panel);
        await _tab(tester);
        expect(_focusedButton, isNotNull);
      });
    }

    testWidgets('the focus rests when its $view row was scrolled away', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: _files(200),
      );
      await _tabTo(tester, 'file_0003.dart', 'Discard', viewMode);
      panel.position.jumpTo(panel.position.maxScrollExtent);
      await tester.pumpAndSettle();
      final offset = panel.position.pixels;
      await panel.refresh(tester, _without(_files(200), <int>[3]));
      expect(panel.position.pixels, closeTo(offset, 31));
      await _expectRestingFocus(tester, panel);
    });

    testWidgets('the focus rests when its $view row loses the button', (
      tester,
    ) async {
      GitChangeEntry module({required bool dirty}) => _file(
        'src/dir_0/file_0003.dart',
        submodule: GitSubmoduleStatus(
          commitChanged: true,
          trackedChanges: dirty,
          untrackedChanges: false,
          inspectable: true,
        ),
      );
      List<GitChangeEntry> entries({required bool dirty}) => <GitChangeEntry>[
        ..._without(_files(8), <int>[3]),
        module(dirty: dirty),
      ];
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: entries(dirty: false),
      );
      await _tabTo(tester, 'file_0003.dart', 'Discard', viewMode);
      await panel.refresh(tester, entries(dirty: true));
      expect(_action('file_0003.dart', 'Stage', viewMode), findsOneWidget);
      expect(_action('file_0003.dart', 'Discard', viewMode), findsNothing);
      await _expectRestingFocus(tester, panel);
    });

    testWidgets('the focus rests when its $view row is collapsed', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: <GitChangeEntry>[
          ..._files(8),
          _file('zz.dart'),
          _file('zz.dart', area: .untracked),
        ],
      );
      await _tabTo(tester, 'file_0003.dart', 'Discard', viewMode);
      await tester.tap(
        find.text(viewMode == GitDiffViewMode.tree ? 'dir_0' : 'Unstaged'),
      );
      await tester.pumpAndSettle();
      expect(_row('file_0003.dart', viewMode), findsNothing);
      await _expectRestingFocus(tester, panel);
      await panel.refresh(tester, <GitChangeEntry>[
        ..._without(_files(8), <int>[3]),
        _file('zz.dart'),
      ]);
      await _expectRestingFocus(tester, panel);
    });

    testWidgets('a $view file leaves while its Discard question is open', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: _files(30),
      );
      await _tabTo(tester, 'file_0003.dart', 'Discard', viewMode);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      final inDialog = FocusManager.instance.primaryFocus;
      await panel.refresh(tester, _without(_files(30), <int>[3]));
      expect(FocusManager.instance.primaryFocus, inDialog);

      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(_focusedButton, ('file_0004.dart', 'Discard'));
    });

    testWidgets('$view files whose names look the same all stay listed', (
      tester,
    ) async {
      List<GitChangeEntry> twins() => <GitChangeEntry>[
        _file('caf\uFFFD.dart', area: .untracked, added: 1),
        _file('caf\uFFFD.dart', area: .untracked, added: 2),
      ];
      List<GitChangeEntry> others(int count) => <GitChangeEntry>[
        for (final entry in _files(count)) _file(entry.path, area: .untracked),
      ];
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: <GitChangeEntry>[...twins(), ...others(2)],
      );
      // Few enough rows to be on screen together.
      final steps = <(List<GitChangeEntry>, int, int)>[
        (<GitChangeEntry>[...twins(), ...others(2)], 2, 2),
        (<GitChangeEntry>[...twins(), ...others(3)], 2, 3),
        (
          <GitChangeEntry>[
            _file('aaa.dart', area: .untracked),
            ...twins(),
            ...others(3),
          ],
          2,
          3,
        ),
        (<GitChangeEntry>[twins().last, ...others(3)], 1, 3),
        (<GitChangeEntry>[...twins(), ...others(1)], 2, 1),
        (others(4), 0, 4),
      ];
      for (final (entries, twinRows, otherRows) in steps) {
        await panel.refresh(tester, entries);
        expect(tester.takeException(), isNull);
        expect(_row('caf\uFFFD.dart', viewMode), findsNWidgets(twinRows));
        expect(find.textContaining('file_'), findsNWidgets(otherRows));
      }
    });
  }

  testWidgets('the focus rests when the list becomes empty', (tester) async {
    final panel = await _pump(tester, entries: _files(1));
    await _tabTo(tester, 'file_0000.dart', 'Discard', .flat);
    await panel.refresh(tester, const <GitChangeEntry>[]);
    expect(find.text('No changes'), findsOneWidget);
    await _expectRestingFocus(tester, panel);
  });

  testWidgets('the focus stays with its file when a row without buttons '
      'appears above it', (tester) async {
    final panel = await _pump(tester, entries: _files(30));
    await _tabTo(tester, 'file_0004.dart', 'Discard', .flat);
    await panel.refresh(tester, <GitChangeEntry>[
      ..._files(30),
      _file('src/dir_0/file_0001x', submodule: _dirtyInside),
    ]);
    expect(find.textContaining('file_0001x'), findsOneWidget);
    expect(_focusedButton, ('file_0004.dart', 'Discard'));
  });

  testWidgets('files that look the same inside a submodule stay listed', (
    tester,
  ) async {
    final entries = <GitChangeEntry>[
      _file('b_module', submodule: _dirtyInside),
    ];
    final twins = <GitChangeEntry>[
      _file('caf\uFFFD.dart', added: 1),
      _file('caf\uFFFD.dart', added: 2),
      _file('other.dart'),
    ];
    final panel = await _pump(tester, entries: entries, submodule: twins);
    await tester.tap(find.text('b_module'));
    await tester.pumpAndSettle();
    expect(find.textContaining('caf'), findsNWidgets(2));

    panel.backend.gitSubmoduleStatusResult = GitStatusResult(
      entries: <GitChangeEntry>[_file('aaa.dart'), ...twins],
    );
    await panel.refresh(tester, entries);
    expect(tester.takeException(), isNull);
    expect(find.textContaining('caf'), findsNWidgets(2));
    expect(find.textContaining('.dart'), findsNWidgets(4));
  });
}

List<GitChangeEntry> _without(List<GitChangeEntry> entries, List<int> gone) =>
    <GitChangeEntry>[
      for (final (index, entry) in entries.indexed)
        if (!gone.contains(index)) entry,
    ];

/// The file and the action of the focused button.
(String?, String?)? get _focusedButton {
  final button = FocusManager.instance.primaryFocus?.context
      ?.findAncestorWidgetOfExactType<AleraIconButton>();
  return button == null ? null : (_focusedFile, button.tooltip);
}

Future<void> _focusButton(
  WidgetTester tester,
  String file,
  String action,
  GitDiffViewMode viewMode,
) async {
  Focus.of(
    tester.element(
      find.descendant(
        of: _action(file, action, viewMode),
        matching: find.byType(Icon),
      ),
    ),
  ).requestFocus();
  await tester.pumpAndSettle();
}

/// Reaches the button with Tab, so the buttons before it were focused too.
Future<void> _tabTo(
  WidgetTester tester,
  String file,
  String action,
  GitDiffViewMode viewMode,
) async {
  await _focusButton(tester, 'file_0000.dart', 'Stage', viewMode);
  for (var i = 0; i < 40 && _focusedButton != (file, action); i++) {
    await _tab(tester);
  }
  expect(_focusedButton, (file, action));
}

/// The focus is on the list and no button: Enter and Space do nothing.
Future<void> _expectRestingFocus(WidgetTester tester, _Panel panel) async {
  expect(
    FocusManager.instance.primaryFocus?.debugLabel,
    'Source Control changes',
  );
  panel.backend.calls.clear();
  await tester.sendKeyEvent(LogicalKeyboardKey.enter);
  await tester.sendKeyEvent(LogicalKeyboardKey.space);
  await tester.pumpAndSettle();
  expect(panel.backend.calls, isEmpty);
  expect(find.byType(AleraConfirmDialog), findsNothing);
}
