// The test builds legacy widgets on purpose: they stand in for dependencies
// that still import package:flutter/material.dart.
// ignore: deprecated_member_use
import 'package:flutter/material.dart' as legacy;
import 'package:alera/src/design_system/compat/legacy_material_scope.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:gpt_markdown/gpt_markdown.dart';
import 'package:material_ui/material_ui.dart';

const Color _primary = Color(0xFF00897B);

Widget _app(Widget child) => MaterialApp(
  theme: ThemeData(colorScheme: ColorScheme.fromSeed(seedColor: _primary)),
  builder: (context, home) => AleraLegacyMaterialBridge(child: home!),
  home: Scaffold(body: child),
);

void main() {
  testWidgets('legacy widgets see the app theme and localizations', (
    tester,
  ) async {
    late legacy.ThemeData legacyTheme;
    late legacy.MaterialLocalizations legacyLocalizations;
    await tester.pumpWidget(
      _app(
        Builder(
          builder: (context) {
            legacyTheme = legacy.Theme.of(context);
            legacyLocalizations = legacy.MaterialLocalizations.of(context);
            return const SizedBox.shrink();
          },
        ),
      ),
    );

    final modernTheme = Theme.of(tester.element(find.byType(Scaffold)));
    expect(legacyTheme.colorScheme.primary, modernTheme.colorScheme.primary);
    expect(legacyLocalizations.okButtonLabel, isNotEmpty);
  });

  testWidgets('a markdown task list builds under a material_ui Scaffold', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(
        const LegacyMaterialScope(child: GptMarkdown('- [ ] task\n- [x] done')),
      ),
    );

    expect(tester.takeException(), isNull);
    expect(find.byType(legacy.Checkbox), findsNWidgets(2));
  });

  testWidgets('a legacy InkWell can be tapped', (tester) async {
    var taps = 0;
    await tester.pumpWidget(
      _app(
        Center(
          child: LegacyMaterialScope(
            child: legacy.InkWell(
              onTap: () => taps++,
              child: const SizedBox.square(dimension: 40),
            ),
          ),
        ),
      ),
    );

    await tester.tap(find.byType(legacy.InkWell));
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
    expect(taps, 1);
  });

  testWidgets('the scope keeps the surrounding text style', (tester) async {
    const style = TextStyle(fontSize: 17, color: Color(0xFF123456));
    await tester.pumpWidget(
      _app(
        const DefaultTextStyle(
          style: style,
          maxLines: 2,
          child: LegacyMaterialScope(child: Text('kept')),
        ),
      ),
    );

    final inner = DefaultTextStyle.of(tester.element(find.text('kept')));
    expect(inner.style.fontSize, 17);
    expect(inner.style.color, const Color(0xFF123456));
    expect(inner.maxLines, 2);
  });
}
