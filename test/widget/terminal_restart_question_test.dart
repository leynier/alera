import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/presentation/terminal_surface.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'command_terminal_test_doubles.dart';

void main() {
  late List<String> restarted;
  late _BrokenTerminal first;
  late _BrokenTerminal second;
  setUp(() {
    restarted = <String>[];
    first = _BrokenTerminal('build', restarted);
    second = _BrokenTerminal('server', restarted);
  });

  Future<void> show(
    WidgetTester tester,
    _BrokenTerminal? terminal, {
    Object? key,
    bool settle = true,
  }) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          settingsControllerProvider.overrideWith(_DefaultSettings.new),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: terminal == null
                ? const SizedBox.shrink()
                : TerminalSurface(
                    key: key == null ? null : ValueKey<Object>(key),
                    session: terminal,
                  ),
          ),
        ),
      ),
    );
    if (settle) {
      await tester.pumpAndSettle();
    }
  }

  final restart = find.widgetWithText(FilledButton, 'Restart Terminal');

  Future<void> ask(WidgetTester tester) async {
    await tester.tap(find.widgetWithText(OutlinedButton, 'Restart Terminal'));
    await tester.pumpAndSettle();
    expect(restart, findsOneWidget);
  }

  Future<void> expectClosedWithoutRestart(WidgetTester tester) async {
    final open = restart.evaluate().isNotEmpty;
    if (open) {
      await tester.tap(restart);
      await tester.pumpAndSettle();
    }
    expect(restarted, isEmpty);
    expect(open, isFalse, reason: 'the question must close by itself');
  }

  testWidgets('the question names its terminal', (tester) async {
    await show(tester, first);
    await ask(tester);

    expect(find.textContaining('"build"'), findsOneWidget);
  });

  testWidgets('another terminal on the screen closes the question', (
    tester,
  ) async {
    await show(tester, first);
    await ask(tester);
    await show(tester, second);

    await expectClosedWithoutRestart(tester);
  });

  testWidgets('another tab or workspace closes the question', (tester) async {
    await show(tester, first, key: 'first');
    await ask(tester);
    await show(tester, second, key: 'second');

    await expectClosedWithoutRestart(tester);
  });

  testWidgets('a click just after it closed leaves the page alone', (
    tester,
  ) async {
    await show(tester, first);
    await ask(tester);
    final center = tester.getCenter(restart);
    await show(tester, second, settle: false);
    await tester.tapAt(center);
    await tester.pumpAndSettle();

    expect(find.byType(TerminalSurface), findsOneWidget);
    await expectClosedWithoutRestart(tester);
  });

  testWidgets('a terminal that goes away and comes back is not restarted', (
    tester,
  ) async {
    await show(tester, first);
    await ask(tester);
    await show(tester, null);
    await show(tester, first);

    await expectClosedWithoutRestart(tester);
  });

  testWidgets('the same terminal restarts after a rebuild', (tester) async {
    await show(tester, first);
    await ask(tester);
    await show(tester, first);
    await tester.tap(restart);
    await tester.pumpAndSettle();

    expect(restarted, <String>['build']);
  });
}

class _BrokenTerminal(final String title, final List<String> _restarted)
    extends FakeCommandTerminalSession {
  this : super(tabId: title);

  @override
  String get displayTitle => title;

  @override
  String? get errorMessage => 'The shell stopped.';

  @override
  bool get canRestart => true;

  @override
  Future<void> restart() async => _restarted.add(title);
}

class _DefaultSettings() extends SettingsController {
  @override
  AleraSettings build() => AleraSettings.defaults;
}
