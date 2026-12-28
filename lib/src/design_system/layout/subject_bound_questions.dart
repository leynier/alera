import 'dart:async';

import 'package:material_ui/material_ui.dart';

/// Dialogs, menus and pickers that ask about what a widget shows.
///
/// The shell reuses the state of a panel when another workspace comes to the
/// screen, so a `mounted` check after the answer does not prove that the answer
/// still belongs to what the widget shows.
mixin SubjectBoundQuestions<W extends StatefulWidget> on State<W> {
  final Set<_OpenQuestion<W>> _openQuestions = <_OpenQuestion<W>>{};

  /// What the questions of this widget are about, compared with `==`.
  @protected
  Object questionSubject(W widget);

  /// Returns the answer of the one dialog or menu that [ask] opens before its
  /// first `await`.
  ///
  /// When the subject changes or this widget goes away first, the question
  /// closes and the answer is null, even if the same subject comes back. A
  /// question about something else than [questionSubject] says so in [about].
  Future<T?> askAboutSubject<T>(
    Future<T?> Function() ask, {
    Object Function(W widget)? about,
  }) async {
    final navigator = Navigator.of(context, rootNavigator: true);
    final routeBelow = _topRouteOf(navigator);
    final answer = ask();
    final route = _topRouteOf(navigator);
    final question = _OpenQuestion<W>(
      navigator,
      identical(route, routeBelow) ? null : route,
      about ?? questionSubject,
    );
    _openQuestions.add(question);
    try {
      final result = await answer;
      return question.outdated ? null : result;
    } finally {
      _openQuestions.remove(question);
    }
  }

  @override
  void didUpdateWidget(W oldWidget) {
    super.didUpdateWidget(oldWidget);
    _closeQuestions(
      (question) => question.about(oldWidget) != question.about(widget),
    );
  }

  @override
  void dispose() {
    _closeQuestions((_) => true);
    super.dispose();
  }

  void _closeQuestions(bool Function(_OpenQuestion<W> question) isOutdated) {
    for (final question in _openQuestions.where(isOutdated)) {
      question.outdated = true;
      // Routes cannot be removed while the tree builds.
      // After the frame, not at its end: only then does the navigator swallow
      // the clicks that arrive before the closed question leaves the screen.
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => scheduleMicrotask(question.close),
      );
    }
  }
}

/// [SubjectBoundQuestions.askAboutSubject] for a widget below the one that owns
/// the subject, such as a row that opens a menu.
Future<T?> askAboutEnclosingSubject<T>(
  BuildContext context,
  Future<T?> Function() ask,
) => context.findAncestorStateOfType<SubjectBoundQuestions>()!.askAboutSubject(
  ask,
);

class _OpenQuestion<W>(
  final NavigatorState navigator,
  final Route<Object?>? route,
  final Object Function(W widget) about,
) {
  bool outdated = false;

  void close() {
    if (route case final route? when navigator.mounted && route.isActive) {
      navigator.removeRoute(route);
    }
  }
}

/// `showMenu` does not hand out its route. A predicate that accepts the first
/// route reads the top of the navigator without popping anything.
Route<Object?>? _topRouteOf(NavigatorState navigator) {
  Route<Object?>? top;
  navigator.popUntil((route) {
    top = route;
    return true;
  });
  return top;
}
