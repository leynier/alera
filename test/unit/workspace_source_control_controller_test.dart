import 'dart:async';

import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/application/workspace_source_control_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_submodule_status_provider.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_git_backend.dart';
import 'fake_source_control_watcher.dart';

const _workspacePath = '/tmp/workspace';

GitStatusResult _statusWith(int entryCount) {
  return GitStatusResult(
    entries: <GitChangeEntry>[
      for (var index = 0; index < entryCount; index += 1)
        GitChangeEntry(
          path: 'file_$index.dart',
          area: .unstaged,
          status: .modified,
          added: 1,
          removed: 0,
        ),
    ],
  );
}

Future<(ProviderContainer, WorkspaceSourceControlController)> _boot(
  FakeGitBackend backend,
  FakeSourceControlWatcher watcher,
) async {
  final container = ProviderContainer(
    overrides: [
      gitBackendProvider.overrideWithValue(backend),
      sourceControlWatcherProvider.overrideWithValue(watcher),
    ],
  );
  final provider = workspaceSourceControlControllerProvider(_workspacePath);
  final subscription = container.listen(provider, (_, _) {});
  addTearDown(subscription.close);
  addTearDown(container.dispose);
  await container.read(provider.future);
  container.read(provider.notifier).attachView();
  // Let the visible surface's watcher subscription attach.
  await Future.pause(const Duration(milliseconds: 10));
  return (container, container.read(provider.notifier));
}

void main() {
  test(
    'shared checkout consumers retain one watcher until the last closes',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final container = ProviderContainer(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(watcher),
        ],
      );
      addTearDown(container.dispose);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final first = container.listen(provider, (_, _) {});
      await container.read(provider.future);
      container.read(provider.notifier).attachView();
      await container.pump();
      final initialLoads = backend.calls
          .where((call) => call.method == 'status')
          .length;
      final neighbors = List.generate(
        12,
        (_) => container.listen(provider, (_, _) {}),
      );
      for (final _ in neighbors) {
        container.read(provider.notifier).attachView();
      }
      await container.pump();
      expect(watcher.startCount, 1);
      expect(
        backend.calls.where((call) => call.method == 'status').length,
        initialLoads,
      );

      container.read(provider.notifier).detachView();
      first.close();
      for (final neighbor in neighbors.take(11)) {
        container.read(provider.notifier).detachView();
        neighbor.close();
      }
      await container.pump();
      expect(watcher.stopCount, 0);
      backend.gitStatusResult = _statusWith(3);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 350));
      expect(neighbors.last.read().requireValue.status.entries, hasLength(3));
      expect(
        backend.calls.where((call) => call.method == 'status').length,
        initialLoads + 1,
      );

      container.read(provider.notifier).detachView();
      neighbors.last.close();
      await container.pump();
      expect(watcher.stopCount, 1);
      final reopened = container.listen(provider, (_, _) {});
      addTearDown(reopened.close);
      await container.read(provider.future);
      container.read(provider.notifier).attachView();
      await container.pump();
      expect(watcher.startCount, 2);
    },
  );

  test('a watch signal reloads source control state', () async {
    final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, _) = await _boot(backend, watcher);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);

    expect(container.read(provider).requireValue.status.entries, hasLength(1));
    expect(watcher.startCount, 1);

    // Simulate an external change picked up by the native watcher.
    backend.gitStatusResult = _statusWith(3);
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));

    expect(container.read(provider).requireValue.status.entries, hasLength(3));
  });

  test('watch signals are deferred while an action is in flight', () async {
    final backend = _BlockingFetchGitBackend()
      ..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, controller) = await _boot(backend, watcher);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);

    final fetchFuture = controller.fetch();
    await Future.pause(const Duration(milliseconds: 10));
    expect(container.read(provider).requireValue.isBusy, isTrue);

    // External change arrives mid-action: it must not reload yet.
    backend.gitStatusResult = _statusWith(5);
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));
    expect(container.read(provider).requireValue.status.entries, hasLength(1));
    expect(container.read(provider).requireValue.isBusy, isTrue);

    // Action completes and reloads, surfacing the latest status.
    backend.gate.complete();
    await fetchFuture;
    expect(container.read(provider).requireValue.isBusy, isFalse);
    expect(container.read(provider).requireValue.status.entries, hasLength(5));
  });

  test(
    'watch signals queue a trailing reload while one is in flight',
    () async {
      final backend = _BlockingStatusGitBackend()
        ..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, _) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final gate = Completer<void>();

      backend.statusGates.add(gate);
      backend.gitStatusResult = _statusWith(2);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 350));

      backend.gitStatusResult = _statusWith(3);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 10));
      gate.complete();
      await Future.pause(const Duration(milliseconds: 450));

      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(3),
      );
      expect(
        backend.calls.where((call) => call.method == 'status').length,
        greaterThanOrEqualTo(3),
      );
    },
  );

  test('slow initial loads do not overlap observation refresh', () async {
    final gate = Completer<void>();
    final backend = _BlockingStatusGitBackend()..statusGates.add(gate);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final container = ProviderContainer(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(watcher),
      ],
    );
    addTearDown(container.dispose);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    container.read(provider.notifier).attachView();
    await Future.pause(const Duration(milliseconds: 350));
    expect(backend.calls.where((call) => call.method == 'status').length, 1);
    gate.complete();
    await container.read(provider.future);
    await Future.pause(const Duration(milliseconds: 350));
    expect(backend.calls.where((call) => call.method == 'status').length, 2);
  });

  test('Git actions wait for an existing background read', () async {
    final backend = _BlockingStatusGitBackend();
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, controller) = await _boot(backend, watcher);
    await Future.pause(const Duration(milliseconds: 350));
    final gate = Completer<void>();
    backend.statusGates.add(gate);
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));
    final stage = controller.stage('a.dart');
    await Future.pause(const Duration(milliseconds: 10));
    expect(backend.calls.where((call) => call.method == 'stage'), isEmpty);
    gate.complete();
    await stage;
    expect(backend.calls.where((call) => call.method == 'stage').length, 1);
    expect(
      container
          .read(workspaceSourceControlControllerProvider(_workspacePath))
          .requireValue
          .isBusy,
      isFalse,
    );
  });

  test('disposing the controller stops the watcher', () async {
    final backend = FakeGitBackend()..gitStatusResult = _statusWith(0);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final container = ProviderContainer(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(watcher),
      ],
    );
    final provider = workspaceSourceControlControllerProvider(_workspacePath);
    final subscription = container.listen(provider, (_, _) {});
    await container.read(provider.future);
    container.read(provider.notifier).attachView();
    await Future.pause(const Duration(milliseconds: 10));
    expect(watcher.startCount, 1);

    subscription.close();
    container.dispose();
    await Future.pause(const Duration(milliseconds: 10));

    expect(watcher.stopCount, 1);
  });

  test('parent actions ignore submodule worktree-only entries', () async {
    final backend = FakeGitBackend();
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (_, controller) = await _boot(backend, watcher);
    const entry = GitChangeEntry(
      path: 'modules/sample',
      area: .unstaged,
      status: .modified,
      submodule: GitSubmoduleStatus(
        commitChanged: false,
        trackedChanges: true,
        untrackedChanges: false,
        inspectable: true,
      ),
    );

    await controller.stageEntry(entry);
    await controller.discardEntry(entry);

    expect(backend.calls.where((call) => call.method == 'stage'), isEmpty);
    expect(backend.calls.where((call) => call.method == 'discard'), isEmpty);
  });

  test('a refused file does not stop the other files', () async {
    final backend = _RefusingGitBackend(<String>{'', 'src/a.txt'});
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (_, controller) = await _boot(backend, watcher);
    final entries = <GitChangeEntry>[
      for (final path in <String>['', 'src/a.txt', 'b.txt'])
        GitChangeEntry(path: path, area: .untracked, status: .untracked),
    ];

    await expectLater(
      controller.discardEntries(entries),
      throwsA(
        isA<GitConflictException>().having(
          (error) => error.context,
          'context',
          '\nsrc/a.txt',
        ),
      ),
    );

    expect(
      backend.calls.map((call) => call.args['filePath']).whereType<String>(),
      <String>['', 'src/a.txt', 'b.txt'],
    );
  });

  test('a rename with an inexact name is one request', () async {
    final backend = FakeGitBackend();
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (_, controller) = await _boot(backend, watcher);
    GitChangeEntry rename(GitChangeArea area, String from, String to) =>
        GitChangeEntry(path: to, oldPath: from, area: area, status: .renamed);

    await controller.stageEntry(rename(.unstaged, 'a.txt', 'b\u{FFFD}'));
    await controller.unstageEntry(rename(.staged, 'a\u{FFFD}', 'b.txt'));
    await controller.discardEntry(rename(.unstaged, 'a\u{FFFD}', 'b\u{FFFD}'));
    await controller.stageEntry(rename(.unstaged, 'a.txt', 'b.txt'));

    expect(
      backend.calls
          .where((call) => call.args.containsKey('filePath'))
          .map(
            (call) => (call.method, call.args['area'], call.args['filePath']),
          ),
      <(String, Object?, Object?)>[
        ('stageArea', GitChangeArea.unstaged, 'b\u{FFFD}'),
        ('unstageArea', GitChangeArea.staged, 'a\u{FFFD}'),
        ('discardArea', GitChangeArea.unstaged, 'b\u{FFFD}'),
        ('stage', null, 'a.txt'),
        ('stage', null, 'b.txt'),
      ],
    );
  });

  test('one-sided submodule ranges are not expandable', () {
    const entry = GitChangeEntry(
      path: 'modules/sample',
      area: .staged,
      status: .deleted,
      submodule: GitSubmoduleStatus(
        commitChanged: true,
        trackedChanges: false,
        untrackedChanges: false,
        inspectable: false,
      ),
    );

    expect(entry.isExpandableSubmodule, isFalse);
    expect(entry.canDiscardFromParent, isFalse);
  });

  test(
    'checkoutBranch switches the current branch and reloads state',
    () async {
      final backend = FakeGitBackend()
        ..sourceBranches = <String>['main', 'feature']
        ..gitRepositoryStateResult = const GitRepositoryState(branch: 'main');
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);

      final activeBranch = await controller.checkoutBranch('feature');

      expect(
        backend.calls
            .where((call) => call.method == 'checkoutBranch')
            .single
            .args,
        <String, Object?>{'path': _workspacePath, 'branch': 'feature'},
      );
      expect(
        container.read(provider).requireValue.repositoryState.branch,
        'feature',
      );
      expect(activeBranch, 'feature');
    },
  );

  test(
    'createAndCheckoutBranch creates a branch from HEAD and reloads state',
    () async {
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(branch: 'main');
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);

      await controller.createAndCheckoutBranch('ship/login');

      expect(
        backend.calls
            .where((call) => call.method == 'createAndCheckoutBranch')
            .single
            .args,
        <String, Object?>{'path': _workspacePath, 'branch': 'ship/login'},
      );
      expect(
        container.read(provider).requireValue.repositoryState.branch,
        'ship/login',
      );
    },
  );

  test('submodule provider loads lazily and prefixes child paths', () async {
    final backend = FakeGitBackend()
      ..gitSubmoduleStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/child.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, _) = await _boot(backend, watcher);
    final provider = workspaceSubmoduleStatusProvider(
      workspacePath: _workspacePath,
      submodulePath: 'modules/sample',
      area: .staged,
    );

    expect(
      backend.calls.where((call) => call.method == 'submoduleStatus'),
      isEmpty,
    );
    final result = await container.read(provider.future);

    expect(result.entries.single.path, 'modules/sample/lib/child.dart');
    expect(result.entries.single.area, GitChangeArea.staged);
    expect(result.entries.single.submoduleRoot, 'modules/sample');
    expect(
      backend.calls
          .where((call) => call.method == 'submoduleStatus')
          .single
          .args,
      <String, Object?>{
        'path': _workspacePath,
        'submodulePath': 'modules/sample',
        'area': GitChangeArea.staged,
      },
    );
  });
}

class _BlockingFetchGitBackend extends FakeGitBackend {
  final Completer<void> gate = Completer<void>();

  @override
  Future<void> fetch(String path) async {
    await gate.future;
  }
}

class _BlockingStatusGitBackend extends FakeGitBackend {
  final List<Completer<void>> statusGates = <Completer<void>>[];

  @override
  Future<GitStatusResult> status(String path) async {
    calls.add(GitBackendCall('status', <String, Object?>{'path': path}));
    final result = gitStatusResult;
    if (statusGates.isNotEmpty) {
      await statusGates.removeAt(0).future;
    }
    return result;
  }
}

class _RefusingGitBackend(final Set<String> refused) extends FakeGitBackend {
  @override
  Future<void> discardArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  }) async {
    await super.discardArea(path: path, area: area, filePath: filePath);
    if (refused.contains(filePath)) {
      throw GitConflictException(filePath!);
    }
  }
}
