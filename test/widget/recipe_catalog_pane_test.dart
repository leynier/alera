import 'dart:async';

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/runs/application/recipe_catalog_draft.dart';
import 'package:alera/src/features/runs/presentation/recipe_catalog_pane.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera/src/features/runs/application/run_providers.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/workbench_fixture.dart';
import '../support/recipe_catalog_fixture.dart';

void main() {
  testWidgets('workspace selector recovers when its workspace disappears', (
    tester,
  ) async {
    final workbench = _FileOpenWorkbench();
    await _pumpProjectRecipe(tester, workbench);
    await tester.tap(find.byType(DropdownButtonFormField<String>));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Other Project / Current Workspace').last);
    await tester.pumpAndSettle();
    FormFieldState<String> field() =>
        tester.state(find.byType(DropdownButtonFormField<String>));
    expect(field().value, 'ws-2');
    workbench.setWorkspaceAvailable(false);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(field().value, '');
    workbench.setWorkspaceAvailable(true);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(field().value, 'ws-2');
  });

  testWidgets('Open File uses the source workspace without a preview', (
    tester,
  ) async {
    final workbench = _FileOpenWorkbench();
    await _pumpProjectRecipe(tester, workbench);
    await tester.tap(find.text('Open File'));
    await tester.pumpAndSettle();
    expect(workbench.actions, contains('workspace:ws-1'));
    expect(workbench.opens, [(false, false)]);
    expect(tester.takeException(), isNull);
  });

  for (final platform in [TargetPlatform.linux, TargetPlatform.macOS]) {
    testWidgets('Mod+Open File previews opposite panel on $platform', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = platform;
      final workbench = _FileOpenWorkbench()
        .._pendingSelection = Completer<void>();
      await _pumpProjectRecipe(tester, workbench);
      final key = platform == TargetPlatform.macOS
          ? LogicalKeyboardKey.metaLeft
          : LogicalKeyboardKey.controlLeft;
      await tester.sendKeyDownEvent(key);
      await tester.tap(find.text('Open File'));
      await tester.pump();
      expect(workbench.opens, isEmpty);
      await tester.sendKeyUpEvent(key);
      workbench._pendingSelection!.complete();
      await tester.pumpAndSettle();
      expect(workbench.opens, [(true, true)]);
      expect(tester.takeException(), isNull);
      debugDefaultTargetPlatformOverride = null;
    });
  }

  testWidgets('compact navigation preserves visible search and clear', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(420, 850));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final repository = CatalogTestRepository()
      ..entries = [
        {'source': recipeCatalogRecord['source'], 'name': 'Feature Delivery'},
        {
          'source': {'origin': 'builtin', 'id': 'quick-fix'},
          'name': 'Quick Fix',
        },
      ];
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          recipeRepositoryProvider.overrideWithValue(repository),
          workbenchControllerProvider.overrideWith(BoardTestWorkbench.new),
        ],
        child: MaterialApp(
          theme: buildAleraDarkTheme(),
          home: const Scaffold(body: RecipeCatalogPane()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Quick Fix'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'Feature');
    await tester.pumpAndSettle();
    expect(find.text('Quick Fix'), findsNothing);
    await tester.tap(find.text('Feature Delivery'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Recipes'));
    await tester.pumpAndSettle();
    expect(find.text('Feature'), findsOneWidget);
    expect(find.text('Quick Fix'), findsNothing);
    expect(find.byTooltip('Clear'), findsOneWidget);
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    expect(find.text('Quick Fix'), findsOneWidget);
    expect(find.text('Feature Delivery'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a recipesChanged event refreshes the list in place', (
    tester,
  ) async {
    final repository = CatalogTestRepository();
    addTearDown(repository.changes.close);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          recipeRepositoryProvider.overrideWithValue(repository),
          workbenchControllerProvider.overrideWith(BoardTestWorkbench.new),
        ],
        child: MaterialApp(
          theme: buildAleraDarkTheme(),
          home: const Scaffold(body: RecipeCatalogPane()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(repository.lists, 1);
    expect(find.text('Quick Fix'), findsNothing);
    repository.entries = [
      {'source': recipeCatalogRecord['source'], 'name': 'Feature Delivery'},
      {
        'source': {'origin': 'personal', 'id': 'quick-fix'},
        'name': 'Quick Fix',
      },
    ];
    repository.changes
      ..add(null)
      ..add(null);
    await tester.pump(const Duration(milliseconds: 700));
    await tester.pumpAndSettle();
    expect(repository.lists, 2, reason: 'a burst of events reads once');
    expect(find.text('Quick Fix'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  for (final (newerDraft, copy, renamed) in [
    (false, false, false),
    (true, false, false),
    (true, true, false),
    (true, true, true),
  ]) {
    testWidgets(
      'save after closing reconciles draft, newer=$newerDraft copy=$copy renamed=$renamed',
      (tester) async {
        final pending = Completer<Map<String, Object?>>();
        final repository = CatalogTestRepository()..pendingSave = pending;
        final container = ProviderContainer(
          overrides: [
            recipeRepositoryProvider.overrideWithValue(repository),
            workbenchControllerProvider.overrideWith(BoardTestWorkbench.new),
          ],
        );
        addTearDown(container.dispose);
        Widget app(Widget child) => UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            theme: buildAleraDarkTheme(),
            home: Scaffold(body: child),
          ),
        );
        await tester.pumpWidget(app(const RecipeCatalogPane()));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Feature Delivery'));
        await tester.pumpAndSettle();
        await tester.tap(
          find.text(copy ? 'Copy To Personal' : 'Edit Personal'),
        );
        await tester.pumpAndSettle();
        await tester.tap(find.text('Save Personal'));
        await tester.pump();
        expect(repository.saves, 1);
        await tester.pumpWidget(app(const SizedBox()));
        await tester.pumpWidget(app(const RecipeCatalogPane()));
        await tester.pumpAndSettle();
        if (newerDraft) {
          await tester.enterText(
            find.widgetWithText(TextField, 'portable document'),
            'newer draft',
          );
        }
        if (renamed) repository.validatedId = 'renamed-copy';
        pending.complete({...recipeCatalogRecord, 'catalogRevision': 4});
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(
          container.read(recipeCatalogDraftProvider)!.revision,
          renamed ? null : 4,
        );
        expect(
          find.textContaining('Catalog Revision ${renamed ? 3 : 4}'),
          findsOneWidget,
        );
        if (newerDraft) expect(find.text('newer draft'), findsOneWidget);
        repository.pendingSave = null;
        repository.requiredRevision = renamed ? null : 4;
        await tester.tap(find.text('Save Personal'));
        await tester.pumpAndSettle();
        expect(repository.savedRevisions, [
          copy ? null : 3,
          renamed ? null : 4,
        ]);
        expect(find.text('Personal recipe saved.'), findsOneWidget);
        expect(container.read(recipeCatalogDraftProvider), isNull);
      },
    );
  }

  testWidgets('failed save preserves edit and navigation retains draft', (
    tester,
  ) async {
    final repository = CatalogTestRepository();
    final container = ProviderContainer(
      overrides: [
        recipeRepositoryProvider.overrideWithValue(repository),
        workbenchControllerProvider.overrideWith(BoardTestWorkbench.new),
      ],
    );
    addTearDown(container.dispose);
    Widget app(Widget child) => UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: buildAleraDarkTheme(),
        home: Scaffold(body: child),
      ),
    );
    await tester.pumpWidget(app(const RecipeCatalogPane()));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Feature Delivery'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit Personal'));
    await tester.pumpAndSettle();
    final input = find.widgetWithText(TextField, 'portable document');
    await tester.enterText(input, 'retained draft');
    repository.failure = StateError(
      'The recipe changed. Refresh before saving.',
    );
    await tester.tap(find.text('Save Personal'));
    await tester.pumpAndSettle();
    expect(find.text('retained draft'), findsOneWidget);
    expect(repository.saves, 1);
    await tester.pumpWidget(app(const SizedBox()));
    await tester.pumpWidget(app(const RecipeCatalogPane()));
    await tester.pumpAndSettle();
    expect(find.text('retained draft'), findsOneWidget);
    await tester.tap(find.text('Discard Edit'));
    await tester.pumpAndSettle();
    expect(container.read(recipeCatalogDraftProvider), isNull);
  });

  testWidgets('editing cannot overwrite a different personal id', (
    tester,
  ) async {
    final repository = CatalogTestRepository()..validatedId = 'another-id';
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          recipeRepositoryProvider.overrideWithValue(repository),
          workbenchControllerProvider.overrideWith(BoardTestWorkbench.new),
        ],
        child: MaterialApp(
          theme: buildAleraDarkTheme(),
          home: const Scaffold(body: RecipeCatalogPane()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Feature Delivery'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit Personal'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save Personal'));
    await tester.pumpAndSettle();
    expect(repository.saves, 0);
    expect(find.textContaining('Keep the recipe id'), findsOneWidget);
  });
}

const _projectSource = <String, Object?>{
  'origin': 'project',
  'id': 'feature-delivery',
  'workspaceId': 'ws-1',
  'path': '.alera/workflows/feature-delivery.yaml',
};

Future<void> _pumpProjectRecipe(
  WidgetTester tester,
  _FileOpenWorkbench workbench,
) async {
  final repository = _ProjectCatalogTestRepository();
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        recipeRepositoryProvider.overrideWithValue(repository),
        workbenchControllerProvider.overrideWith(() => workbench),
      ],
      child: MaterialApp(
        theme: buildAleraDarkTheme(),
        home: const Scaffold(body: RecipeCatalogPane()),
      ),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.text('Feature Delivery'));
  await tester.pumpAndSettle();
  expect(find.text('Open File'), findsOneWidget);
}

class _ProjectCatalogTestRepository extends CatalogTestRepository {
  _ProjectCatalogTestRepository() {
    entries = [
      {'source': _projectSource, 'name': 'Feature Delivery'},
    ];
  }

  @override
  Future<Map<String, Object?>> read(Map<String, Object?> source) async => {
    ...recipeCatalogRecord,
    'source': _projectSource,
  };
}

class _FileOpenWorkbench extends BoardTestWorkbench {
  Completer<void>? _pendingSelection;
  final opens = <(bool, bool)>[];

  void setWorkspaceAvailable(bool available) {
    final original = boardWorkbenchState();
    state = state.copyWith(
      workspacesByProject: {
        ...original.workspacesByProject,
        if (!available) 'project-2': [],
      },
    );
  }

  @override
  Future<void> selectWorkspace({
    required Project project,
    required Workspace workspace,
  }) async {
    if (_pendingSelection != null) await _pendingSelection!.future;
    await super.selectWorkspace(project: project, workspace: workspace);
  }

  @override
  Future<WorkspaceTabRecord> openEditorTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    String? sourceKey,
    bool preview = false,
    bool oppositePanel = false,
  }) async {
    opens.add((preview, oppositePanel));
    final now = DateTime.utc(2026);
    return WorkspaceTabRecord(
      id: 'recipe-file',
      workspaceId: workspace.id,
      title: relativePath,
      createdAt: now,
      updatedAt: now,
    );
  }
}
