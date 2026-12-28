import 'dart:async';

import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_panel.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../unit/fake_git_backend.dart';
import '../unit/fake_source_control_watcher.dart';

const _first = (id: 'first', path: '/first', root: null);
const _second = (id: 'second', path: '/second', root: null);

typedef _Shown = ({String id, String path, String? root});

/// Everything the panel can ask Git to change.
const _changes = <String>{
  'stage',
  'stageArea',
  'unstage',
  'unstageArea',
  'discard',
  'discardArea',
  'commit',
  'amendCommit',
  'stash',
  'stashPop',
  'checkoutBranch',
  'createAndCheckoutBranch',
};

/// One question of the panel: [open] it, then [answer] it.
class const _Question(
  final String name, {
  required final Future<void> Function(WidgetTester tester) open,
  required final Finder Function() answer,
  required final String change,
  final bool mainCheckout = false,
});

Future<void> _tap(WidgetTester tester, Finder finder, {int? buttons}) async {
  await tester.tap(finder, buttons: buttons ?? kPrimaryButton);
  await tester.pumpAndSettle();
}

Future<void> _chooseAction(WidgetTester tester, String label) async {
  await _tap(tester, find.byTooltip('Source Control Actions'));
  await _tap(tester, find.text(label).last);
}

Finder _button(String label) => find.widgetWithText(FilledButton, label);

final _questions = <_Question>[
  _Question(
    'discard one file',
    open: (tester) => _tap(tester, find.byTooltip('Discard').last),
    answer: () => _button('Discard'),
    change: 'discard',
  ),
  _Question(
    'discard a section',
    open: (tester) => _tap(tester, find.byTooltip('Discard').first),
    answer: () => _button('Discard'),
    change: 'discardArea',
  ),
  _Question(
    'discard everything',
    open: (tester) => _chooseAction(tester, 'Discard All'),
    answer: () => _button('Discard'),
    change: 'discard',
  ),
  _Question(
    'discard the filtered files',
    open: (tester) async {
      await _tap(tester, find.byTooltip('Search Files'));
      await tester.enterText(
        find.byWidgetPredicate(
          (widget) =>
              widget is TextField &&
              widget.decoration?.hintText == 'Filter files...',
        ),
        'changed',
      );
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Discard').first);
      expect(find.textContaining('hidden by the filter'), findsOneWidget);
    },
    answer: () => _button('Discard'),
    change: 'discardArea',
  ),
  _Question(
    'the menu of a file',
    open: (tester) => _tap(
      tester,
      find.text('lib/changed.dart'),
      buttons: kSecondaryMouseButton,
    ),
    answer: () => find.byWidgetPredicate(
      (widget) => widget is AleraDropdownEntry && widget.label == 'Stage',
    ),
    change: 'stage',
  ),
  _Question(
    'the actions menu',
    open: (tester) => _tap(tester, find.byTooltip('Source Control Actions')),
    answer: () => find.text('Stash'),
    change: 'stash',
  ),
  _Question(
    'amend the commit',
    open: (tester) => _chooseAction(tester, 'Commit Amend'),
    answer: () => _button('Amend'),
    change: 'amendCommit',
  ),
  _Question(
    'pick a stash to pop',
    open: (tester) => _chooseAction(tester, 'Stash Pop'),
    answer: () => find.text('stash@{0}'),
    change: 'stashPop',
  ),
  _Question(
    'pick a branch',
    open: (tester) => _tap(tester, find.byTooltip('Switch Branch')),
    answer: () => find.text('feature'),
    change: 'checkoutBranch',
  ),
  _Question(
    'change the shared branch',
    open: (tester) async {
      await _tap(tester, find.byTooltip('Switch Branch'));
      await _tap(tester, find.text('feature'));
    },
    answer: () => _button('Change Branch'),
    change: 'checkoutBranch',
    mainCheckout: true,
  ),
];

void main() {
  for (final question in _questions) {
    group(question.name, () {
      testWidgets('runs nothing after the workspace changes', (tester) async {
        final panel = _PanelHarness(tester, question);
        await panel.show(_first);
        await panel.ask();

        await panel.show(_second);

        await panel.expectClosedWithoutChanges();
      });

      testWidgets('runs nothing after going away and back', (tester) async {
        final panel = _PanelHarness(tester, question);
        await panel.show(_first);
        await panel.ask();

        await panel.show(_second);
        await panel.show(_first);

        await panel.expectClosedWithoutChanges();
      });

      testWidgets('a click just after it closed leaves the page alone', (
        tester,
      ) async {
        final panel = _PanelHarness(tester, question);
        await panel.show(_first);
        await panel.ask();
        final answer = tester.getCenter(question.answer());

        // One frame closes the question; the next one has not come yet.
        await panel.show(_second, settle: false);
        await tester.tapAt(answer);
        await tester.pumpAndSettle();

        expect(find.byType(WorkspaceGitDiffPanel), findsOneWidget);
        await panel.expectClosedWithoutChanges();
      });

      testWidgets('closes when the workspace is removed', (tester) async {
        final panel = _PanelHarness(tester, question);
        await panel.show(_first);
        await panel.ask();

        await panel.show(null);

        await panel.expectClosedWithoutChanges();
      });

      testWidgets('still works after a refresh of the same workspace', (
        tester,
      ) async {
        final panel = _PanelHarness(tester, question);
        await panel.show(_first);
        await panel.ask();

        await panel.refresh();
        await panel.show(_first, name: 'Renamed');
        expect(question.answer(), findsOneWidget);
        await _tap(tester, question.answer());

        expect(panel.changes, <(String, Object?)>[(question.change, '/first')]);
      });
    });
  }

  final discardFile = _questions.first;

  testWidgets('two workspaces on one folder do not share a question', (
    tester,
  ) async {
    final panel = _PanelHarness(tester, discardFile);
    await panel.show(_first);
    await panel.ask();

    await panel.show((id: 'sibling', path: _first.path, root: null));

    await panel.expectClosedWithoutChanges();
  });

  testWidgets('another source control root closes the question', (
    tester,
  ) async {
    final panel = _PanelHarness(tester, discardFile);
    await panel.show((id: 'first', path: '/first', root: 'app'));
    await panel.ask();

    await panel.show((id: 'first', path: '/first', root: 'server'));

    await panel.expectClosedWithoutChanges();
  });

  testWidgets('branches that load late do not open over another workspace', (
    tester,
  ) async {
    final branches = Completer<void>();
    final panel = _PanelHarness(
      tester,
      _questions.firstWhere((question) => question.name == 'pick a branch'),
      backend: _SlowBranchesBackend(branches.future),
    );
    await panel.show(_first);
    await _tap(tester, find.byTooltip('Switch Branch'));
    await panel.show(_second);
    branches.complete();
    await tester.pumpAndSettle();

    expect(find.text('Create Branch'), findsNothing);
  });

  group('a slow commit', () {
    final message = find.byWidgetPredicate(
      (widget) =>
          widget is TextField && widget.decoration?.hintText == 'Message',
    );
    String typed(WidgetTester tester) =>
        tester.widget<TextField>(message).controller!.text;

    Future<(_PanelHarness, _SlowCommitBackend)> commit(
      WidgetTester tester,
    ) async {
      final backend = _SlowCommitBackend();
      final panel = _PanelHarness(tester, discardFile, backend: backend);
      await panel.show(_first);
      await tester.enterText(message, 'fix: first');
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(InkWell, 'Commit'));
      await tester.pump();
      return (panel, backend);
    }

    Future<void> finish(WidgetTester tester, _SlowCommitBackend backend) async {
      backend.finish.complete();
      await tester.pump();
      await tester.pumpAndSettle();
    }

    testWidgets('keeps the message typed in another workspace', (tester) async {
      final (panel, backend) = await commit(tester);
      await panel.show(_second, settle: false);
      await tester.pump(const Duration(milliseconds: 100));
      await tester.enterText(message, 'feat: second');
      expect(typed(tester), 'feat: second');
      await finish(tester, backend);

      expect(panel.changes, <(String, Object?)>[('commit', '/first')]);
      expect(typed(tester), 'feat: second');
      await panel.show(_first);
      expect(typed(tester), isEmpty);
    });

    testWidgets('clears its message in a sibling on the same folder', (
      tester,
    ) async {
      final (panel, backend) = await commit(tester);
      await panel.show((
        id: 'sibling',
        path: _first.path,
        root: null,
      ), settle: false);
      await finish(tester, backend);

      expect(typed(tester), isEmpty);
    });

    testWidgets('clears its own message', (tester) async {
      final (_, backend) = await commit(tester);
      expect(typed(tester), 'fix: first');
      await finish(tester, backend);

      expect(typed(tester), isEmpty);
    });
  });
}

/// Commits only when the test says so.
class _SlowCommitBackend() extends FakeGitBackend {
  final Completer<void> finish = Completer<void>();

  @override
  Future<String> commit({required String path, required String message}) async {
    await finish.future;
    return super.commit(path: path, message: message);
  }
}

class _SlowBranchesBackend(final Future<void> _loaded) extends FakeGitBackend {
  @override
  Future<List<String>> listBranches(String path) async {
    await _loaded;
    return super.listBranches(path);
  }
}

class _PanelHarness(
  final WidgetTester tester,
  final _Question question, {
  FakeGitBackend? backend,
}) {
  final FakeSourceControlWatcher _watcher = FakeSourceControlWatcher();
  final FakeGitBackend _backend = (backend ?? FakeGitBackend())
    ..sourceBranches = <String>['main', 'feature']
    ..gitRepositoryStateResult = const GitRepositoryState(
      branch: 'main',
      upstream: 'origin/main',
      headMessage: 'feat: first',
    )
    ..gitStashEntries = const <GitStashEntry>[
      GitStashEntry(
        index: 0,
        reference: 'stash@{0}',
        message: 'WIP',
        oid: 'abc',
      ),
    ]
    ..gitStatusResult = const GitStatusResult(
      entries: <GitChangeEntry>[
        GitChangeEntry(
          path: 'lib/staged.dart',
          area: .staged,
          status: .modified,
        ),
        GitChangeEntry(
          path: 'lib/changed.dart',
          area: .unstaged,
          status: .modified,
        ),
      ],
    );

  /// What Git was asked to change, and where.
  List<(String, Object?)> get changes => <(String, Object?)>[
    for (final call in _backend.calls)
      if (_changes.contains(call.method)) (call.method, call.args['path']),
  ];

  Future<void> refresh() async {
    _watcher.emitChange();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }

  Future<void> ask() async {
    await question.open(tester);
    expect(question.answer(), findsOneWidget);
  }

  /// Answers when the question is still there, as a person would.
  Future<void> expectClosedWithoutChanges() async {
    final open = question.answer().evaluate().isNotEmpty;
    if (open) {
      await _tap(tester, question.answer());
    }
    expect(changes, isEmpty);
    expect(open, isFalse, reason: 'the question must close by itself');
    expect(tester.takeException(), isNull);
  }

  /// Shows a workspace the way the shell does: in the same panel, without a
  /// key. Null is what remains after the last workspace is removed.
  Future<void> show(
    _Shown? shown, {
    String name = 'Workspace',
    bool settle = true,
  }) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          gitBackendProvider.overrideWithValue(_backend),
          sourceControlWatcherProvider.overrideWithValue(_watcher),
          settingsControllerProvider.overrideWith(_DefaultSettings.new),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 420,
              height: 520,
              child: shown == null ? null : _panel(shown, name),
            ),
          ),
        ),
      ),
    );
    if (settle) {
      await tester.pumpAndSettle();
    }
  }

  Widget _panel(_Shown shown, String name) {
    final root = shown.root;
    return WorkspaceGitDiffPanel(
      workspace: Workspace(
        id: shown.id,
        projectId: 'project',
        name: name,
        path: shown.path,
        createdAt: DateTime.utc(2026),
        updatedAt: DateTime.utc(2026),
        kind: question.mainCheckout ? .main : .linked,
        status: .active,
      ),
      sourceControlScope: WorkspaceSourceControlScope(
        workspaceId: shown.id,
        workspacePath: shown.path,
        path: root == null ? shown.path : '${shown.path}/$root',
      ),
      viewMode: GitDiffViewMode.flat,
      onViewModeChanged: (_) {},
      groupMode: GitDiffGroupMode.byArea,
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
    );
  }
}

class _DefaultSettings() extends SettingsController {
  @override
  AleraSettings build() => AleraSettings.defaults;
}
