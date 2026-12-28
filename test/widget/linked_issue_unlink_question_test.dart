import 'dart:async';

import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/linked_issues/application/linked_issue_providers.dart';
import 'package:alera/src/features/linked_issues/application/linked_issue_repository.dart';
import 'package:alera/src/features/linked_issues/domain/linked_issue.dart';
import 'package:alera/src/features/linked_issues/domain/linked_issue_snapshot.dart';
import 'package:alera/src/features/linked_issues/presentation/workspace_linked_issue_menu.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

class _Repository extends Fake implements LinkedIssueRepository {
  final List<String> unlinked = <String>[];

  @override
  Future<void> unlink(String workspaceId) async => unlinked.add(workspaceId);
}

final Workspace _workspace = Workspace(
  id: 'workspace',
  projectId: 'project',
  name: 'Feature',
  path: '/feature',
  createdAt: DateTime.utc(2026),
  updatedAt: DateTime.utc(2026),
  kind: .main,
  status: .active,
);

LinkedIssueSnapshot _linked(int? number, {String title = 'An issue'}) =>
    LinkedIssueSnapshot(
      supported: true,
      byWorkspace: <String, LinkedIssue>{
        if (number != null)
          'workspace': LinkedIssue(
            workspaceId: 'workspace',
            url: 'https://example.com/issues/$number',
            provider: .github,
            number: number,
            title: title,
            linkedAt: DateTime.utc(2026),
          ),
      },
    );

void main() {
  late _Repository repository;
  late StreamController<LinkedIssueSnapshot> snapshots;

  Future<void> report(WidgetTester tester, LinkedIssueSnapshot snapshot) async {
    snapshots.add(snapshot);
    await tester.pumpAndSettle();
  }

  Future<void> ask(WidgetTester tester) async {
    repository = _Repository();
    snapshots = StreamController<LinkedIssueSnapshot>.broadcast();
    addTearDown(snapshots.close);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          linkedIssueRepositoryProvider.overrideWithValue(repository),
          linkedIssueSnapshotProvider.overrideWith((ref) => snapshots.stream),
        ],
        child: MaterialApp(
          home: Consumer(
            builder: (context, ref, _) {
              ref.watch(linkedIssueSnapshotProvider);
              return TextButton(
                onPressed: () => launchLinkedIssueMenuAction(
                  context,
                  workspace: _workspace,
                  action: unlinkIssueMenuAction,
                ),
                child: const Text('Open'),
              );
            },
          ),
        ),
      ),
    );
    await report(tester, _linked(1));
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.text('Unlink Issue #1?'), findsOneWidget);
  }

  Future<void> confirm(WidgetTester tester) async {
    await tester.tap(find.widgetWithText(FilledButton, 'Unlink Issue'));
    await tester.pumpAndSettle();
  }

  testWidgets('another link that arrived meanwhile stays', (tester) async {
    final toasts = <String>[];
    final subscription = AleraToast.stream.listen(
      (toast) => toasts.add(toast.message),
    );
    addTearDown(subscription.cancel);
    await ask(tester);
    await report(tester, _linked(2));
    await confirm(tester);

    expect(repository.unlinked, isEmpty);
    expect(toasts, <String>[
      'The linked issue changed, so nothing was unlinked from Feature.',
    ]);
  });

  testWidgets('a link that is already gone is not removed again', (
    tester,
  ) async {
    await ask(tester);
    await report(tester, _linked(null));
    await confirm(tester);

    expect(repository.unlinked, isEmpty);
  });

  testWidgets('the named link goes, also after its details refresh', (
    tester,
  ) async {
    await ask(tester);
    await report(tester, _linked(1, title: 'Edited'));
    await confirm(tester);

    expect(repository.unlinked, <String>['workspace']);
  });
}
