import 'dart:async';

import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/subject_bound_questions.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

class const _Asker({
  required final String subject,
  required final void Function(String subject, bool? answer) onAnswer,
  final bool opensQuestion = true,
}) extends StatefulWidget {
  @override
  State<_Asker> createState() => _AskerState();
}

class _AskerState extends State<_Asker> with SubjectBoundQuestions<_Asker> {
  @override
  Object questionSubject(_Asker widget) => widget.subject;

  @override
  Widget build(BuildContext context) => Builder(
    builder: (context) => TextButton(
      onPressed: () async {
        final answer = await askAboutEnclosingSubject(
          context,
          () => widget.opensQuestion
              ? showDialog<bool>(
                  context: context,
                  builder: (_) => const AleraConfirmDialog(
                    title: 'Sure?',
                    message: 'It cannot be undone.',
                    confirmLabel: 'Confirm',
                  ),
                )
              : Future<bool>.value(true),
        );
        widget.onAnswer(widget.subject, answer);
      },
      child: const Text('Ask'),
    ),
  );
}

void main() {
  final answers = <(String, bool?)>[];
  setUp(answers.clear);

  Future<void> show(
    WidgetTester tester,
    String? subject, {
    bool opensQuestion = true,
    bool settle = true,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: subject == null
              ? const SizedBox.shrink()
              : _Asker(
                  subject: subject,
                  opensQuestion: opensQuestion,
                  onAnswer: (subject, answer) => answers.add((subject, answer)),
                ),
        ),
      ),
    );
    if (settle) {
      await tester.pumpAndSettle();
    }
  }

  Future<void> ask(WidgetTester tester) async {
    await tester.tap(find.text('Ask'));
    await tester.pumpAndSettle();
  }

  testWidgets('an answer about the same subject is returned', (tester) async {
    await show(tester, 'first');
    await ask(tester);
    await show(tester, 'first');
    await tester.tap(find.text('Confirm'));
    await tester.pumpAndSettle();

    expect(answers, <(String, bool?)>[('first', true)]);
  });

  testWidgets('a change of subject closes the question without an answer', (
    tester,
  ) async {
    await show(tester, 'first');
    await ask(tester);
    await show(tester, 'second');

    expect(find.text('Sure?'), findsNothing);
    expect(answers, <(String, bool?)>[('second', null)]);

    await ask(tester);
    await tester.tap(find.text('Confirm'));
    await tester.pumpAndSettle();
    expect(answers.last, ('second', true));
  });

  testWidgets('a widget that goes away takes its question with it', (
    tester,
  ) async {
    await show(tester, 'first');
    await ask(tester);
    await show(tester, null);

    expect(find.text('Sure?'), findsNothing);
    expect(answers, <(String, bool?)>[('first', null)]);
  });

  testWidgets('a dialog that something else opened on top stays', (
    tester,
  ) async {
    await show(tester, 'first');
    await ask(tester);
    showDialog<void>(
      context: tester.element(find.text('Sure?')),
      builder: (_) => const AlertDialog(title: Text('Unrelated')),
    );
    await tester.pumpAndSettle();
    await show(tester, 'second');

    expect(find.text('Sure?'), findsNothing);
    expect(find.text('Unrelated'), findsOneWidget);
  });

  testWidgets('a change during the closing animation keeps the answer', (
    tester,
  ) async {
    await show(tester, 'first');
    await ask(tester);
    await tester.tap(find.text('Confirm'));
    await show(tester, 'second');

    expect(tester.takeException(), isNull);
    expect(answers, <(String, bool?)>[('first', true)]);
  });

  testWidgets('a click or a key just after the change leaves the page alone', (
    tester,
  ) async {
    Future<void> expectPage(String subject) async {
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.text('Ask'), findsOneWidget);
      expect(find.text('Sure?'), findsNothing);
      expect(answers.last, (subject, null));
    }

    for (final button in <String>['Confirm', 'Cancel']) {
      await show(tester, 'first');
      await ask(tester);
      final center = tester.getCenter(find.text(button));
      await show(tester, 'second $button', settle: false);
      await tester.tapAt(center);
      await expectPage('second $button');
    }
    for (final key in <LogicalKeyboardKey>[.enter, .escape]) {
      await show(tester, 'first');
      await ask(tester);
      Focus.of(tester.element(find.text('Confirm'))).requestFocus();
      await tester.pump();
      await show(tester, 'second ${key.keyId}', settle: false);
      await tester.sendKeyEvent(key);
      await expectPage('second ${key.keyId}');
    }
  });

  testWidgets('a question that closed before its turn is not closed again', (
    tester,
  ) async {
    await show(tester, 'first');
    for (final closeFirst in <void Function(BuildContext question)>[
      (question) => Navigator.of(question).pop(true),
      (question) =>
          Navigator.of(question).removeRoute(ModalRoute.of(question)!),
    ]) {
      await show(tester, 'first');
      answers.clear();
      await ask(tester);
      final question = tester.element(find.text('Sure?'));
      // Runs after the frame that changes the subject, ahead of the question.
      tester.binding.addPostFrameCallback(
        (_) => scheduleMicrotask(() => closeFirst(question)),
      );
      await show(tester, 'second');

      expect(tester.takeException(), isNull);
      expect(find.text('Ask'), findsOneWidget);
      expect(answers, <(String, bool?)>[('second', null)]);
    }
  });

  testWidgets('a question of an app that is gone needs no closing', (
    tester,
  ) async {
    await show(tester, 'first');
    await ask(tester);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
  });

  testWidgets('an answer that needed no question leaves the page alone', (
    tester,
  ) async {
    await show(tester, 'first', opensQuestion: false);
    await ask(tester);
    await show(tester, 'second', opensQuestion: false);

    expect(answers, <(String, bool?)>[('first', true)]);
    expect(find.text('Ask'), findsOneWidget);
  });
}
