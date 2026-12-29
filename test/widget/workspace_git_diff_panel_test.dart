import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_service.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/application/workspace_source_control_controller.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_panel.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';
import '../unit/fake_source_control_watcher.dart';

part 'workspace_git_diff_panel_preview_test_cases.dart';
part 'workspace_git_diff_panel_context_menu_test_cases.dart';
part 'workspace_git_diff_panel_branch_test_cases.dart';
part 'workspace_git_diff_panel_filtered_actions_test_cases.dart';

void main() {
  _registerWorkspaceGitDiffPanelPreviewTests();
  _registerWorkspaceGitDiffPanelContextMenuTests();
  _registerWorkspaceGitDiffPanelBranchTests();
  _registerWorkspaceGitDiffPanelFilteredActionTests();
  testWidgets('git diff panel hides zero-valued line counts', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
            added: 12,
            removed: 0,
          ),
        ],
      );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(
            FakeSourceControlWatcher(),
          ),
          settingsControllerProvider.overrideWith(
            () => _PanelSettingsController(.defaults),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 360,
              height: 420,
              child: WorkspaceGitDiffPanel(
                workspace: _workspace(),
                sourceControlScope: _sourceControlScope(),
                viewMode: .flat,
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

    expect(find.text('+12'), findsOneWidget);
    expect(find.text('-0'), findsNothing);
  });

  testWidgets('git diff panel shows relative paths in flat rows', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/foo.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'test/foo.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(
            FakeSourceControlWatcher(),
          ),
          settingsControllerProvider.overrideWith(
            () => _PanelSettingsController(.defaults),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 360,
              height: 420,
              child: WorkspaceGitDiffPanel(
                workspace: _workspace(),
                sourceControlScope: _sourceControlScope(),
                viewMode: .flat,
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

    expect(find.text('lib/foo.dart'), findsOneWidget);
    expect(find.text('test/foo.dart'), findsOneWidget);
    expect(find.text('foo.dart'), findsNothing);
  });

  testWidgets('stage all dispatches workspace scoped stage', (tester) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stage').single.args,
      <String, Object?>{'path': '/tmp/project', 'filePath': null},
    );
  });

  testWidgets('focused source control root scopes actions and diff tabs', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );
    final opened =
        <
          ({
            String? relativePath,
            String? gitDiffRoot,
            WorkspaceGitDiffScope scope,
          })
        >[];
    final workspace = _workspace(path: '/tmp/project');
    final sourceControlScope = WorkspaceSourceControlScope(
      workspaceId: workspace.id,
      workspacePath: workspace.path,
      path: '/tmp/project/packages/app',
      relativeRoot: 'packages/app',
    );
    var cleared = false;

    await _pumpPanel(
      tester,
      backend: backend,
      workspace: workspace,
      sourceControlScope: sourceControlScope,
      onClearSourceControlRoot: () => cleared = true,
      onOpenGitDiff:
          ({
            area,
            relativePath,
            gitDiffRoot,
            required scope,
            bool preview = false,
            bool oppositePanel = false,
          }) async {
            opened.add((
              relativePath: relativePath,
              gitDiffRoot: gitDiffRoot,
              scope: scope,
            ));
          },
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('packages/app'), findsOneWidget);

    await tester.tap(find.byTooltip('All Changes'));
    await tester.pumpAndSettle();

    expect(opened.single.relativePath, isNull);
    expect(opened.single.gitDiffRoot, 'packages/app');
    expect(opened.single.scope, WorkspaceGitDiffScope.all);

    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stage').single.args,
      <String, Object?>{'path': '/tmp/project/packages/app', 'filePath': null},
    );

    await tester.tap(find.byTooltip('Clear Source Control Root'));
    await tester.pumpAndSettle();

    expect(cleared, isTrue);
  });

  testWidgets(
    'commit expansion survives history reloads and prunes removed commits',
    (tester) async {
      GitHistoryResult history(String id, String subject) => GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: id,
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: id,
            parentIds: const <String>[],
            subject: subject,
            message: subject,
          ),
        ],
      );

      final watcher = FakeSourceControlWatcher();
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          upstream: 'origin/main',
        )
        ..gitHistoryResult = history('abc123456789', 'Add Feature')
        ..gitCommitCompareResult = const GitCommitCompareResult(
          summary: GitCommitCompareSummary(
            commitOid: 'abc123456789',
            parentOid: null,
            compareRef: 'abc1234',
            baseRef: 'empty-tree',
            changedFiles: 1,
            status: .ready,
          ),
          entries: <GitCommitChangeEntry>[
            GitCommitChangeEntry(
              path: 'lib/new.dart',
              oldPath: 'lib/old.dart',
              status: .renamed,
            ),
          ],
        );

      await _pumpPanel(tester, backend: backend, watcher: watcher);
      await tester.pumpAndSettle();
      await tester.tap(find.text('COMMITS'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add Feature'));
      await tester.pumpAndSettle();

      final commitFile = find.textContaining('lib/old.dart -> lib/new.dart');
      expect(commitFile, findsOneWidget);

      backend.gitHistoryResult = history('abc123456789', 'Add Feature');
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(commitFile, findsOneWidget);
      expect(
        backend.calls.where((call) => call.method == 'commitCompare'),
        hasLength(1),
      );

      backend.gitHistoryResult = history('def987654321', 'Replacement Commit');
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(find.text('Add Feature'), findsNothing);
      expect(find.text('Replacement Commit'), findsOneWidget);

      backend.gitHistoryResult = history('abc123456789', 'Add Feature');
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(find.text('Add Feature'), findsOneWidget);
      expect(commitFile, findsNothing);
    },
  );

  testWidgets('collapsed commits panel reloads after successful git actions', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      )
      ..gitHistoryResult = const GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: 'old123',
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: 'old123',
            parentIds: <String>[],
            subject: 'Old Commit',
            message: 'Old Commit',
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();
    expect(find.text('Old Commit'), findsOneWidget);

    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();
    backend.gitHistoryResult = const GitHistoryResult(
      currentRef: GitHistoryItemRef(
        id: 'refs/heads/main',
        name: 'main',
        revision: 'new123',
      ),
      hasIncomingChanges: false,
      hasOutgoingChanges: false,
      hasMore: false,
      limit: 50,
      items: <GitHistoryItem>[
        GitHistoryItem(
          id: 'new123',
          parentIds: <String>['old123'],
          subject: 'New Commit',
          message: 'New Commit',
        ),
      ],
    );

    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();

    expect(find.text('New Commit'), findsOneWidget);
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(2),
    );
  });

  testWidgets('collapsed commits panel ignores stale in-flight history loads', (
    tester,
  ) async {
    final firstHistory = Completer<GitHistoryResult>();
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      )
      ..gitHistoryResultQueue.add(firstHistory.future);

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.text('COMMITS'));
    await tester.pump();
    await tester.tap(find.text('COMMITS'));
    await tester.pump();

    backend.gitHistoryResult = const GitHistoryResult(
      currentRef: GitHistoryItemRef(
        id: 'refs/heads/main',
        name: 'main',
        revision: 'new123',
      ),
      hasIncomingChanges: false,
      hasOutgoingChanges: false,
      hasMore: false,
      limit: 50,
      items: <GitHistoryItem>[
        GitHistoryItem(
          id: 'new123',
          parentIds: <String>[],
          subject: 'New Commit',
          message: 'New Commit',
        ),
      ],
    );
    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();

    firstHistory.complete(
      const GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: 'old123',
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: 'old123',
            parentIds: <String>[],
            subject: 'Old Commit',
            message: 'Old Commit',
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();

    expect(find.text('New Commit'), findsOneWidget);
    expect(find.text('Old Commit'), findsNothing);
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(2),
    );
  });

  testWidgets(
    'expanded commits panel reloads when watch summary is unchanged',
    (tester) async {
      final watcher = FakeSourceControlWatcher();
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          upstream: 'origin/main',
          headMessage: 'Old Commit',
        )
        ..gitHistoryResult = const GitHistoryResult(
          currentRef: GitHistoryItemRef(
            id: 'refs/heads/main',
            name: 'main',
            revision: 'old123',
          ),
          hasIncomingChanges: false,
          hasOutgoingChanges: false,
          hasMore: false,
          limit: 50,
          items: <GitHistoryItem>[
            GitHistoryItem(
              id: 'old123',
              parentIds: <String>[],
              subject: 'Old Commit',
              message: 'Old Commit',
            ),
          ],
        );

      await _pumpPanel(tester, backend: backend, watcher: watcher);
      await tester.pumpAndSettle();

      await tester.tap(find.text('COMMITS'));
      await tester.pumpAndSettle();
      expect(find.text('Old Commit'), findsOneWidget);

      backend
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          upstream: 'origin/main',
          headMessage: 'Old Commit',
        )
        ..gitHistoryResult = const GitHistoryResult(
          currentRef: GitHistoryItemRef(
            id: 'refs/heads/main',
            name: 'main',
            revision: 'new123',
          ),
          hasIncomingChanges: false,
          hasOutgoingChanges: false,
          hasMore: false,
          limit: 50,
          items: <GitHistoryItem>[
            GitHistoryItem(
              id: 'new123',
              parentIds: <String>['old123'],
              subject: 'New Commit',
              message: 'New Commit',
            ),
          ],
        );
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(find.text('New Commit'), findsOneWidget);
      expect(find.text('Old Commit'), findsNothing);
      expect(
        backend.calls.where((call) => call.method == 'history'),
        hasLength(2),
      );
    },
  );

  testWidgets('source control actions align with the content edges', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    final splitButton = find.ancestor(
      of: find.text('Stage All'),
      matching: find.byWidgetPredicate(
        (widget) => widget is SizedBox && widget.height == 28,
      ),
    );
    expect(splitButton, findsOneWidget);
    final splitButtonRect = tester.getRect(splitButton);
    final messageFieldRect = tester.getRect(_messageField());
    final refreshRect = tester.getRect(find.byTooltip('Refresh'));
    expect(splitButtonRect.height, 28);
    expect(splitButtonRect.left, closeTo(messageFieldRect.left, 0.1));
    expect(splitButtonRect.right, closeTo(messageFieldRect.right, 0.1));
    expect(refreshRect.right, closeTo(messageFieldRect.right, 0.1));

    final primaryAction = find.ancestor(
      of: find.text('Stage All'),
      matching: find.byType(InkWell),
    );
    expect(
      tester.widget<InkWell>(primaryAction).mouseCursor,
      SystemMouseCursors.click,
    );

    final dropdownToggle = find.ancestor(
      of: find.descendant(
        of: splitButton,
        matching: find.byIcon(AleraIcons.chevronDown),
      ),
      matching: find.byType(InkWell),
    );
    expect(
      tester.widget<InkWell>(dropdownToggle).mouseCursor,
      SystemMouseCursors.click,
    );
  });

  testWidgets('file actions stage and unstage selected paths', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Unstage').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls
          .where((call) => call.method == 'stage')
          .map((call) => call.args['filePath']),
      contains('lib/new.dart'),
    );
    expect(
      backend.calls
          .where((call) => call.method == 'unstage')
          .map((call) => call.args['filePath']),
      contains('lib/staged.dart'),
    );
  });

  testWidgets('rename file actions include source and destination paths', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            oldPath: 'lib/old.dart',
            area: .untracked,
            status: .renamed,
          ),
          GitChangeEntry(
            path: 'lib/dirty_new.dart',
            oldPath: 'lib/dirty_old.dart',
            area: .unstaged,
            status: .renamed,
          ),
          GitChangeEntry(
            path: 'lib/staged_new.dart',
            oldPath: 'lib/staged_old.dart',
            area: .staged,
            status: .renamed,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Unstage').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Discard').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls
          .where((call) => call.method == 'stage')
          .map((call) => call.args['filePath']),
      containsAllInOrder(<String>['lib/old.dart', 'lib/new.dart']),
    );
    expect(
      backend.calls
          .where((call) => call.method == 'unstage')
          .map((call) => call.args['filePath']),
      containsAllInOrder(<String>[
        'lib/staged_old.dart',
        'lib/staged_new.dart',
      ]),
    );
    expect(
      backend.calls
          .where((call) => call.method == 'discard')
          .map((call) => call.args['filePath']),
      containsAllInOrder(<String>['lib/old.dart', 'lib/new.dart']),
    );
  });

  testWidgets('discard requires confirmation before backend call', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/changed.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Discard').last);
    await tester.pumpAndSettle();
    expect(backend.calls.where((call) => call.method == 'discard'), isEmpty);

    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'discard').single.args,
      <String, Object?>{'path': '/tmp/project', 'filePath': 'lib/changed.dart'},
    );
  });

  testWidgets('failed source control actions keep current changes visible', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..pushError = const GitCliException('rejected push')
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/foo.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Push'));
    await tester.pumpAndSettle();

    expect(find.text('lib/foo.dart'), findsOneWidget);

    expect(find.byTooltip('Refresh'), findsOneWidget);
  });

  testWidgets('refresh stays available after initial load failure', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..statusError = const GitInternalException('index locked');

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('Index locked'), findsOneWidget);

    expect(find.byTooltip('Refresh'), findsOneWidget);

    backend.statusError = null;
    backend.gitStatusResult = const GitStatusResult(
      entries: <GitChangeEntry>[],
    );
    await tester.tap(find.byTooltip('Refresh'));
    await tester.pumpAndSettle();

    expect(find.text('No changes'), findsOneWidget);
    expect(
      backend.calls.where((call) => call.method == 'status').length,
      greaterThanOrEqualTo(2),
    );
  });

  testWidgets('stash is disabled for untracked-only changes', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stash'));
    await tester.pumpAndSettle();

    expect(backend.calls.where((call) => call.method == 'stash'), isEmpty);
  });

  testWidgets('commit uses message and staged entries only', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.enterText(_messageField(), 'commit staged file');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'commit').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'message': 'commit staged file',
      },
    );
    final editableText = _messageEditable(tester);
    expect(editableText.controller.text, isEmpty);
  });

  testWidgets('amend opens head message and submits edited text', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
        headMessage: 'previous commit message',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit Amend'));
    await tester.pumpAndSettle();

    expect(find.text('Amend Commit'), findsOneWidget);
    final amendField = find.byWidgetPredicate(
      (widget) =>
          widget is TextField &&
          widget.controller?.text == 'previous commit message',
    );
    expect(amendField, findsOneWidget);

    await tester.enterText(amendField, 'edited commit message');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Amend'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'amendCommit').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'message': 'edited commit message',
      },
    );
    expect(_messageEditable(tester).controller.text, isEmpty);
  });

  testWidgets('amend is disabled without staged changes', (tester) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
        headMessage: 'previous commit message',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/unstaged.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit Amend'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'amendCommit'),
      isEmpty,
    );
    expect(find.text('Amend Commit'), findsNothing);
  });

  testWidgets('failed commit keeps the typed message', (tester) async {
    final backend = FakeGitBackend()
      ..commitError = const GitInternalException('index locked')
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.enterText(_messageField(), 'commit that fails');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'commit').single.args,
      <String, Object?>{'path': '/tmp/project', 'message': 'commit that fails'},
    );
    final editableText = _messageEditable(tester);
    expect(editableText.controller.text, 'commit that fails');
  });

  testWidgets('commit message clears when workspace path changes', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(
      tester,
      backend: backend,
      workspace: _workspace(id: 'workspace-a', path: '/tmp/project-a'),
    );
    await tester.pumpAndSettle();
    await tester.enterText(_messageField(), 'message for workspace a');
    await tester.pumpAndSettle();
    expect(find.text('message for workspace a'), findsOneWidget);

    await _pumpPanel(
      tester,
      backend: backend,
      workspace: _workspace(id: 'workspace-b', path: '/tmp/project-b'),
    );
    await tester.pumpAndSettle();

    final editableText = _messageEditable(tester);
    expect(editableText.controller.text, isEmpty);
  });

  testWidgets('generated commit message is ignored after workspace changes', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final service = _FakeAiAssistService();

    await _pumpPanel(
      tester,
      backend: backend,
      service: service,
      workspace: _workspace(id: 'workspace-a', path: '/tmp/project-a'),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Generate commit message with AI'));
    await tester.pump();
    expect(service.requests.single.workspacePath, '/tmp/project-a');

    await _pumpPanel(
      tester,
      backend: backend,
      service: service,
      workspace: _workspace(id: 'workspace-b', path: '/tmp/project-b'),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('Generate commit message with AI'));
    await tester.pump();
    expect(service.requests.last.workspacePath, '/tmp/project-b');

    service.completeAt(0, 'feat: stale message');
    await tester.pump();

    expect(find.text('Generating with AI'), findsOneWidget);
    expect(find.byTooltip('Stop generating commit message'), findsOneWidget);
    expect(find.byIcon(AleraIcons.stop), findsNothing);
    expect(tester.widget<TextField>(_messageField()).enabled, isFalse);
    expect(_messageEditable(tester).controller.text, isEmpty);

    final gesture = await tester.createGesture(kind: .mouse);
    await gesture.addPointer();
    await gesture.moveTo(
      tester.getCenter(find.byTooltip('Stop generating commit message')),
    );
    await tester.pump(const Duration(milliseconds: 150));

    expect(find.byIcon(AleraIcons.stop), findsOneWidget);
    await gesture.removePointer();

    service.completeAt(1, 'feat: workspace b message');
    await tester.pumpAndSettle();

    expect(
      _messageEditable(tester).controller.text,
      'feat: workspace b message',
    );
    expect(service.canceled, <String>[
      '/tmp/project-a::${AiAssistOperation.commitMessage.key}',
    ]);
  });

  testWidgets('running commit message generation is canceled on dispose', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final service = _FakeAiAssistService();

    await _pumpPanel(
      tester,
      backend: backend,
      service: service,
      workspace: _workspace(path: '/tmp/project-a'),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Generate commit message with AI'));
    await tester.pump();

    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();

    expect(service.canceled, <String>[
      '/tmp/project-a::${AiAssistOperation.commitMessage.key}',
    ]);
  });

  testWidgets('AI commit message action is hidden when AI Assist is disabled', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(
      tester,
      backend: backend,
      settings: AleraSettings.defaults.copyWith(
        aiAssist: AiAssistSettings.defaults.copyWith(enabled: false),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byTooltip('Generate commit message with AI'), findsNothing);
  });

  test('sync without upstream fails before pull or push', () async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(branch: 'feature');
    final container = ProviderContainer(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(
          FakeSourceControlWatcher(),
        ),
      ],
    );
    addTearDown(container.dispose);
    final provider = workspaceSourceControlControllerProvider('/tmp/project');
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    await container.read(provider.future);

    await expectLater(
      container.read(provider.notifier).sync(),
      throwsA(isA<NoUpstreamException>()),
    );

    expect(backend.calls.where((call) => call.method == 'pull'), isEmpty);
    expect(backend.calls.where((call) => call.method == 'push'), isEmpty);
  });

  testWidgets(
    'sync is disabled without upstream while push remains available',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'feature',
        );

      await _pumpPanel(tester, backend: backend);
      await tester.pumpAndSettle();

      await tester.tap(find.byTooltip('Source Control Actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Sync'));
      await tester.pumpAndSettle();
      expect(backend.calls.where((call) => call.method == 'pull'), isEmpty);
      expect(backend.calls.where((call) => call.method == 'push'), isEmpty);

      await tester.tap(find.text('Push'));
      await tester.pumpAndSettle();
      expect(backend.calls.where((call) => call.method == 'push'), isNotEmpty);
    },
  );

  testWidgets('stash pop opens selector and pops selected stash', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(entries: <GitChangeEntry>[])
      ..gitStashEntries = const <GitStashEntry>[
        GitStashEntry(
          index: 0,
          reference: 'stash@{0}',
          message: 'wip on main',
          oid: 'abc123',
        ),
      ];

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stash Pop'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('stash@{0}'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stashPop').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'stashIndex': 0,
        'stashOid': 'abc123',
      },
    );
  });

  testWidgets('filter narrows visible files without flattening groups', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'test/hidden.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(_filterField(), findsNothing);

    await tester.tap(find.byTooltip('Search Files'));
    await tester.pumpAndSettle();

    await tester.enterText(_filterField(), 'visible');
    await tester.pumpAndSettle();

    expect(find.text('Unstaged'), findsOneWidget);
    expect(find.text('lib/visible.dart'), findsOneWidget);
    expect(find.text('test/hidden.dart'), findsNothing);

    await tester.tap(find.byTooltip('Hide File Filter'));
    await tester.pumpAndSettle();

    expect(_filterField(), findsOneWidget);
    expect(find.text('test/hidden.dart'), findsNothing);

    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();

    expect(_filterField(), findsNothing);
    expect(find.text('lib/visible.dart'), findsOneWidget);
    expect(find.text('test/hidden.dart'), findsOneWidget);
  });

  testWidgets('commit message field has extra top padding', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(entries: <GitChangeEntry>[]);

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    final messageField = tester.widget<TextField>(_messageField());
    expect(messageField.decoration?.suffixIcon, isNull);
    expect(
      messageField.decoration?.contentPadding,
      const EdgeInsets.fromLTRB(
        AleraTokens.space8,
        AleraTokens.space16,
        AleraTokens.space48,
        AleraTokens.space8,
      ),
    );
    final fieldRect = tester.getRect(_messageField());
    final dictationRect = tester.getRect(
      find.byKey(const ValueKey<String>('source-control-dictation-control')),
    );
    expect(
      dictationRect.top - fieldRect.top,
      lessThanOrEqualTo(AleraTokens.space12),
    );
    expect(
      fieldRect.right - dictationRect.right,
      lessThanOrEqualTo(AleraTokens.space12),
    );
  });

  testWidgets('sections and visible rows can be collapsed together', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/dirty.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('lib/dirty.dart'), findsOneWidget);

    await tester.tap(find.byTooltip('Collapse All'));
    await tester.pumpAndSettle();

    expect(find.text('Unstaged'), findsOneWidget);
    expect(find.text('lib/dirty.dart'), findsNothing);

    await tester.tap(find.byTooltip('Expand All'));
    await tester.pumpAndSettle();

    expect(find.text('lib/dirty.dart'), findsOneWidget);
  });

  testWidgets('section and folder actions dispatch scoped area operations', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/src/dirty.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend, viewMode: .tree);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Stage').at(2));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Discard').at(2));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stageArea').first.args,
      <String, Object?>{
        'path': '/tmp/project',
        'area': GitChangeArea.unstaged,
        'filePath': null,
      },
    );
    expect(
      backend.calls.where((call) => call.method == 'stageArea').last.args,
      <String, Object?>{
        'path': '/tmp/project',
        'area': GitChangeArea.unstaged,
        'filePath': 'lib/src',
      },
    );
    expect(
      backend.calls.where((call) => call.method == 'discardArea').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'area': GitChangeArea.unstaged,
        'filePath': 'lib/src',
      },
    );
  });

  testWidgets('flat file rows use leftover width before ellipsizing paths', (
    tester,
  ) async {
    const path = 'lib/src/features/projects/application/projects_service.dart';
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: path,
            area: .unstaged,
            status: .modified,
            added: 2,
            removed: 0,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend, width: 720);
    await tester.pumpAndSettle();

    final pathFinder = find.text(path);
    expect(pathFinder, findsOneWidget);
    final pathRect = tester.getRect(pathFinder);
    final statusRect = tester.getRect(find.text('M'));
    expect(pathRect.width, greaterThan(360));
    expect(statusRect.left - pathRect.right, lessThan(32));
  });
}

Future<void> _pumpPanel(
  WidgetTester tester, {
  required FakeGitBackend backend,
  Workspace? workspace,
  GitDiffViewMode viewMode = GitDiffViewMode.flat,
  GitDiffGroupMode groupMode = GitDiffGroupMode.byArea,
  WorkspaceSourceControlScope? sourceControlScope,
  FakeSourceControlWatcher? watcher,
  AiAssistService? service,
  AleraSettings settings = AleraSettings.defaults,
  OpenGitDiffTabCallback? onOpenGitDiff,
  OpenGitCommitDiffTabCallback? onOpenGitCommitDiff,
  ValueChanged<String>? onOpenFile,
  ValueChanged<String>? onRevealInExplorer,
  VoidCallback? onClearSourceControlRoot,
  WorkspaceSourceControlController Function()? sourceControlController,
  double width = 420,
}) {
  final resolvedWorkspace = workspace ?? _workspace();
  final resolvedScope =
      sourceControlScope ?? _sourceControlScope(resolvedWorkspace);
  return tester.pumpWidget(
    ProviderScope(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(
          watcher ?? FakeSourceControlWatcher(),
        ),
        settingsControllerProvider.overrideWith(
          () => _PanelSettingsController(settings),
        ),
        if (service != null) aiAssistServiceProvider.overrideWithValue(service),
        if (sourceControlController != null)
          workspaceSourceControlControllerProvider(resolvedScope.path)
              .overrideWith(sourceControlController),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: width,
            height: 520,
            child: WorkspaceGitDiffPanel(
              workspace: resolvedWorkspace,
              sourceControlScope: resolvedScope,
              viewMode: viewMode,
              onViewModeChanged: (_) {},
              groupMode: groupMode,
              onGroupModeChanged: (_) {},
              onOpenGitDiff:
                  onOpenGitDiff ??
                  ({
                    area,
                    relativePath,
                    gitDiffRoot,
                    required scope,
                    bool preview = false,
                    bool oppositePanel = false,
                  }) async {},
              onOpenGitCommitDiff:
                  onOpenGitCommitDiff ??
                  ({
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
              onOpenFile: onOpenFile,
              onRevealInExplorer: onRevealInExplorer,
              onClearSourceControlRoot: onClearSourceControlRoot,
            ),
          ),
        ),
      ),
    ),
  );
}

WorkspaceSourceControlScope _sourceControlScope([Workspace? workspace]) {
  final resolved = workspace ?? _workspace();
  return WorkspaceSourceControlScope(
    workspaceId: resolved.id,
    workspacePath: resolved.path,
    path: resolved.path,
  );
}

class _PanelSettingsController(final AleraSettings _settings)
    extends SettingsController {
  @override
  AleraSettings build() => _settings;
}

class _FakeAiAssistService implements AiAssistService {
  final List<AiAssistRequest> requests = <AiAssistRequest>[];
  final List<String> canceled = <String>[];
  final List<Completer<AiAssistResult>> _results =
      <Completer<AiAssistResult>>[];

  @override
  Future<AiAssistResult> generate(AiAssistRequest request) {
    requests.add(request);
    final result = Completer<AiAssistResult>();
    _results.add(result);
    return result.future;
  }

  @override
  void cancel(String workspacePath, AiAssistOperation operation) {
    canceled.add('$workspacePath::${operation.key}');
  }

  void completeAt(int index, String text) {
    _results[index].complete(AiAssistResult(text: text, agentLabel: 'Codex'));
  }
}

Finder _messageField() {
  return find.byWidgetPredicate(
    (widget) => widget is TextField && widget.decoration?.hintText == 'Message',
  );
}

Finder _filterField() {
  return find.byWidgetPredicate(
    (widget) =>
        widget is TextField && widget.decoration?.hintText == 'Filter files...',
  );
}

EditableText _messageEditable(WidgetTester tester) {
  return tester.widget<EditableText>(
    find.descendant(of: _messageField(), matching: find.byType(EditableText)),
  );
}

Workspace _workspace({
  String id = 'workspace-1',
  String path = '/tmp/project',
}) {
  final now = DateTime.utc(2026, 6, 6);
  return Workspace(
    id: id,
    projectId: 'project-1',
    name: 'Main',
    path: path,
    createdAt: now,
    updatedAt: now,
    kind: .main,
    status: .active,
  );
}
