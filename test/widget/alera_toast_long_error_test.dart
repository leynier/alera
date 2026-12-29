import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/feedback/alera_toast_host.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

String _long(String lead) =>
    '$lead: drop it in a terminal with "git stash drop stash@{0}". '.padRight(
      AleraToast.glanceableLength + 1,
      '.',
    );

Future<void> _pumpHost(WidgetTester tester) => tester.pumpWidget(
  MaterialApp(
    theme: buildAleraDarkTheme(),
    home: const Scaffold(body: AleraToastHost()),
  ),
);

void main() {
  testWidgets('a long error stays until it is closed', (tester) async {
    await _pumpHost(tester);
    final message = _long('Conflict');
    AleraToast.publish(message: message, tone: .error);
    await tester.pump();

    await tester.pump(const Duration(minutes: 5));
    expect(find.text(message), findsOneWidget);

    await tester.tap(find.byTooltip('Close'));
    await tester.pump();
    await tester.pump(AleraTokens.durationMid);
    expect(find.text(message), findsNothing);
  });

  testWidgets('its text can be copied while it stays', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await _pumpHost(tester);
    final message = _long('Conflict');
    AleraToast.publish(message: message, tone: .error);
    await tester.pump();

    await tester.tap(find.text('Copy'));
    await tester.pump(AleraToast.longDuration);
    expect(copied, message);
    expect(find.text(message), findsOneWidget);
  });

  testWidgets('a short error and a long warning still leave by themselves', (
    tester,
  ) async {
    await _pumpHost(tester);
    AleraToast.publish(message: 'Nothing to commit.', tone: .error);
    AleraToast.publish(message: _long('Slow'), tone: .warning);
    await tester.pump();
    expect(find.byTooltip('Close'), findsNothing);

    await tester.pump(AleraToast.longDuration);
    await tester.pump(AleraTokens.durationMid);
    expect(find.text('Nothing to commit.'), findsNothing);
    expect(find.text(_long('Slow')), findsNothing);
  });

  testWidgets('errors that were left open make room for the next one', (
    tester,
  ) async {
    await _pumpHost(tester);
    for (final lead in ['one', 'two', 'three', 'four']) {
      AleraToast.publish(message: _long(lead), tone: .error);
    }
    await tester.pump();
    await tester.pump(AleraTokens.durationMid);
    await tester.pump();

    expect(find.text(_long('one')), findsNothing);
    for (final lead in ['two', 'three', 'four']) {
      expect(find.text(_long(lead)), findsOneWidget);
    }
  });
}
