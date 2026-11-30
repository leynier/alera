import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/projects/presentation/widgets/sidebar_resize_handle.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('sidebar resize handle reacts to hover and drag updates', (
    tester,
  ) async {
    final resizedWidths = <double>[];
    final committedWidths = <double>[];

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.centerLeft,
            child: SidebarResizeHandle(
              currentWidth: 240,
              onResize: resizedWidths.add,
              onResizeEnd: committedWidths.add,
            ),
          ),
        ),
      ),
    );

    final animated = find.byType(AnimatedContainer);
    expect(tester.getSize(animated).width, 1);

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer();
    await mouse.moveTo(tester.getCenter(find.byType(SidebarResizeHandle)));
    await tester.pumpAndSettle();
    expect(tester.getSize(animated).width, 2);

    final drag = await tester.startGesture(
      tester.getCenter(find.byType(SidebarResizeHandle)),
    );
    await drag.moveBy(const Offset(24, 0));
    await drag.up();
    await tester.pumpAndSettle();

    expect(resizedWidths, <double>[264]);
    expect(committedWidths, <double>[264]);

    final cancelledDrag = await tester.startGesture(
      tester.getCenter(find.byType(SidebarResizeHandle)),
    );
    await tester.pump();
    await cancelledDrag.cancel();
    await tester.pumpAndSettle();

    await mouse.moveTo(const Offset(400, 400));
    await tester.pumpAndSettle();
    expect(tester.getSize(animated).width, 1);
  });

  testWidgets('double-clicking the handle restores the default width', (
    tester,
  ) async {
    final resizedWidths = <double>[];
    final committedWidths = <double>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.centerLeft,
            child: SidebarResizeHandle(
              currentWidth: 380,
              onResize: resizedWidths.add,
              onResizeEnd: committedWidths.add,
            ),
          ),
        ),
      ),
    );

    final center = tester.getCenter(find.byType(SidebarResizeHandle));
    await tester.tapAt(center);
    await tester.pump(kDoubleTapMinTime);
    await tester.tapAt(center);
    await tester.pumpAndSettle();

    expect(resizedWidths, <double>[AleraTokens.sidebarDefaultWidth]);
    expect(committedWidths.last, AleraTokens.sidebarDefaultWidth);
  });
}
