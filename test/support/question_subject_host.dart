import 'package:alera/src/design_system/layout/subject_bound_questions.dart';
import 'package:flutter/widgets.dart';

/// Stands in for the surface that owns the questions of a widget under test.
class const QuestionSubjectHost({
  super.key,
  final Object subject = 'subject',
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<QuestionSubjectHost> createState() => _QuestionSubjectHostState();
}

class _QuestionSubjectHostState extends State<QuestionSubjectHost>
    with SubjectBoundQuestions<QuestionSubjectHost> {
  @override
  Object questionSubject(QuestionSubjectHost widget) => widget.subject;

  @override
  Widget build(BuildContext context) => widget.child;
}
