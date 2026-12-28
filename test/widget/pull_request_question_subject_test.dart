import 'package:alera/src/features/pull_requests/domain/hosted_review.dart';
import 'package:alera/src/features/pull_requests/domain/review_check.dart';
import 'package:alera/src/features/pull_requests/domain/review_check_details.dart';
import 'package:alera/src/features/pull_requests/domain/review_comment.dart';
import 'package:alera/src/features/pull_requests/domain/review_merge_method.dart';
import 'package:alera/src/features/pull_requests/domain/update_review_result.dart';
import 'package:alera/src/features/pull_requests/presentation/pull_request_review_view.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

HostedReview _review(int number, {String title = 'feat: change'}) =>
    HostedReview(
      provider: .github,
      number: number,
      title: title,
      state: .open,
      url: 'https://example.com/pull/$number',
      author: 'someone',
      mergeable: .mergeable,
      baseBranch: 'main',
      headBranch: 'feature',
    );

void main() {
  for (final action in <String>[
    'Squash and Merge',
    'Close Pull Request',
    'Unlink Pull Request',
    'Convert To Draft',
  ]) {
    group(action, () {
      final ran = <String>[];
      setUp(ran.clear);

      Future<void> show(
        WidgetTester tester,
        HostedReview? review, {
        bool settle = true,
      }) async {
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: review == null
                  ? const SizedBox.shrink()
                  : _view(review, ran.add),
            ),
          ),
        );
        if (settle) {
          await tester.pumpAndSettle();
        }
      }

      final confirm = find.widgetWithText(FilledButton, action);

      Future<void> ask(WidgetTester tester) async {
        await tester.tap(find.byTooltip('Pull Request Actions'));
        await tester.pumpAndSettle();
        await tester.tap(find.text(action).last);
        await tester.pumpAndSettle();
        await tester.tap(find.text(action));
        await tester.pumpAndSettle();
        expect(confirm, findsOneWidget);
      }

      Future<void> expectClosedWithoutChanges(WidgetTester tester) async {
        final open = confirm.evaluate().isNotEmpty;
        if (open) {
          await tester.tap(confirm);
          await tester.pumpAndSettle();
        }
        expect(ran, isEmpty);
        expect(open, isFalse, reason: 'the question must close by itself');
      }

      testWidgets('runs nothing on another pull request', (tester) async {
        await show(tester, _review(1));
        await ask(tester);
        await show(tester, _review(2));

        await expectClosedWithoutChanges(tester);
      });

      testWidgets('runs nothing after the pull request leaves the screen', (
        tester,
      ) async {
        await show(tester, _review(1));
        await ask(tester);
        await show(tester, null);

        await expectClosedWithoutChanges(tester);
      });

      testWidgets('a click just after the menu closed leaves the page alone', (
        tester,
      ) async {
        await show(tester, _review(1));
        await tester.tap(find.byTooltip('Pull Request Actions'));
        await tester.pumpAndSettle();
        final center = tester.getCenter(find.text(action).last);
        await show(tester, _review(2), settle: false);
        await tester.tapAt(center);
        await tester.pumpAndSettle();

        expect(find.byType(PullRequestReviewView), findsOneWidget);
        expect(ran, isEmpty);
      });

      testWidgets('the action menu closes with the pull request', (
        tester,
      ) async {
        await show(tester, _review(1));
        await tester.tap(find.byTooltip('Pull Request Actions'));
        await tester.pumpAndSettle();
        await show(tester, null);

        final open = find.text(action).evaluate().isNotEmpty;
        if (open) {
          await tester.tap(find.text(action));
          await tester.pumpAndSettle();
        }
        expect(tester.takeException(), isNull);
        expect(open, isFalse, reason: 'the menu must close by itself');
      });

      testWidgets('still works after a refresh of the same pull request', (
        tester,
      ) async {
        await show(tester, _review(1));
        await ask(tester);
        await show(tester, _review(1, title: 'feat: edited'));
        await tester.tap(confirm);
        await tester.pumpAndSettle();

        expect(ran, <String>['$action #1']);
      });
    });
  }
}

Widget _view(HostedReview review, void Function(String) ran) {
  final number = '#${review.number}';
  return PullRequestReviewView(
    review: review,
    checks: const <ReviewCheck>[],
    comments: const <ReviewComment>[],
    baseBranches: const <String>['main'],
    mergeMethods: const <ReviewMergeMethod>[.mergeCommit, .squash],
    canCloseReview: true,
    mergeAllowed: true,
    readyAllowed: true,
    canChangeDraftStatus: true,
    canComment: true,
    action: null,
    onOpenUrl: (_) async {},
    onMerge: (method) async => ran('${method.label} $number'),
    onClose: () async => ran('Close Pull Request $number'),
    onUnlink: () async => ran('Unlink Pull Request $number'),
    onDraftStatusChanged: (_) async => ran('Convert To Draft $number'),
    onAddComment: (_) async => true,
    onUpdate: (_) async => UpdateReviewSuccess(review),
    onLoadCheckDetails: (_) async => const ReviewCheckDetails(),
  );
}
