import 'dart:async';
import 'dart:ui' as ui;

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_image_annotation.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_image_annotation_painter.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const ValueKey<String> _surface = ValueKey<String>(
  'agent-chat-image-annotation-surface',
);

final class _Harness {
  final List<(Uint8List, String)> saves = <(Uint8List, String)>[];
  final Completer<void> saved = Completer<void>();
  int cancels = 0;
  bool saveSucceeds = true;
}

Future<_Harness> _pump(WidgetTester tester, ui.Image image) async {
  final harness = _Harness();
  await tester.pumpWidget(
    MaterialApp(
      theme: buildAleraDarkTheme(),
      home: Scaffold(
        body: AgentChatImageAnnotationEditor(
          image: image,
          name: 'shot.jpg',
          onSave: (png, fileName) async {
            harness.saves.add((png, fileName));
            if (!harness.saved.isCompleted) harness.saved.complete();
            return harness.saveSucceeds;
          },
          onCancel: () => harness.cancels += 1,
        ),
      ),
    ),
  );
  return harness;
}

int _strokes(WidgetTester tester) {
  final paint = tester.widget<CustomPaint>(
    find.descendant(
      of: find.byKey(_surface),
      matching: find.byType(CustomPaint),
    ),
  );
  return (paint.painter! as AgentChatAnnotationPainter).strokes.length;
}

Future<void> _draw(WidgetTester tester, {double dy = 0}) async {
  await tester.dragFrom(
    tester.getCenter(find.byKey(_surface)) + Offset(-40, dy),
    const Offset(80, 10),
  );
  await tester.pump();
}

/// Lets the engine finish encoding: its callbacks land in the test zone, so
/// real time passes and each pump flushes them.
Future<void> _settle(WidgetTester tester, bool Function() done) async {
  for (var attempt = 0; attempt < 100 && !done(); attempt += 1) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 20)),
    );
    await tester.pump();
  }
  expect(done(), isTrue);
  await tester.pump();
}

Future<void> _tap(WidgetTester tester, String key) async {
  await tester.tap(find.byKey(ValueKey<String>(key)));
  await tester.pump();
}

Future<ui.Image> _image(WidgetTester tester) async {
  final image = (await tester.runAsync(
    () => createTestImage(width: 64, height: 48, cache: false),
  ))!;
  addTearDown(image.dispose);
  return image;
}

void main() {
  testWidgets('opens on the image with nothing drawn', (tester) async {
    final harness = await _pump(tester, await _image(tester));

    expect(find.byKey(_surface), findsOneWidget);
    expect(_strokes(tester), 0);
    expect(harness.cancels, 0);
  });

  testWidgets('drawing adds strokes, and Undo and Clear take them back', (
    tester,
  ) async {
    await _pump(tester, await _image(tester));

    await _draw(tester);
    await _draw(tester, dy: 20);
    expect(_strokes(tester), 2);

    await _tap(tester, 'agent-chat-annotation-undo');
    expect(_strokes(tester), 1);

    await _tap(tester, 'agent-chat-annotation-clear');
    expect(_strokes(tester), 0);
    // Clear is one step of the history too.
    await _tap(tester, 'agent-chat-annotation-undo');
    expect(_strokes(tester), 1);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.control);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.control);
    await tester.pump();
    expect(_strokes(tester), 0);
  });

  testWidgets('a picked color and width apply to the next stroke', (
    tester,
  ) async {
    await _pump(tester, await _image(tester));

    await _tap(tester, 'agent-chat-annotation-color-Green');
    await _tap(tester, 'agent-chat-annotation-width-Thick');
    await _draw(tester);

    final paint = tester.widget<CustomPaint>(
      find.descendant(
        of: find.byKey(_surface),
        matching: find.byType(CustomPaint),
      ),
    );
    final stroke =
        (paint.painter! as AgentChatAnnotationPainter).strokes.single;
    expect(stroke.color, const Color(0xFF22C55E));
    expect(stroke.width, greaterThan(0));
  });

  testWidgets('Save flattens the drawing into a PNG at the image size', (
    tester,
  ) async {
    final harness = await _pump(tester, await _image(tester));
    await _draw(tester);

    await _tap(tester, 'agent-chat-annotation-save');
    await _settle(tester, () => harness.saved.isCompleted);

    expect(harness.saves, hasLength(1));
    final (png, fileName) = harness.saves.single;
    expect(fileName, 'shot.png');
    final size = await tester.runAsync(() async {
      final codec = await ui.instantiateImageCodec(png);
      final frame = await codec.getNextFrame();
      final result = (frame.image.width, frame.image.height);
      frame.image.dispose();
      codec.dispose();
      return result;
    });
    expect(size, (64, 48));
    expect(harness.cancels, 0);
  });

  testWidgets('Enter saves after drawing following a toolbar click', (
    tester,
  ) async {
    final harness = await _pump(tester, await _image(tester));
    await _tap(tester, 'agent-chat-annotation-color-Red');
    await _draw(tester);

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await _settle(tester, () => harness.saved.isCompleted);

    expect(harness.saves, hasLength(1));
  });

  testWidgets('a failed save keeps the drawing and says so', (tester) async {
    final harness = await _pump(tester, await _image(tester))
      ..saveSucceeds = false;
    await _draw(tester);

    await _tap(tester, 'agent-chat-annotation-save');
    await _settle(tester, () => harness.saved.isCompleted);

    expect(
      find.text('The drawing could not be saved. Try again or cancel.'),
      findsOneWidget,
    );
    expect(_strokes(tester), 1);
  });

  testWidgets('Cancel and Escape leave without saving', (tester) async {
    final harness = await _pump(tester, await _image(tester));
    await _draw(tester);

    await _tap(tester, 'agent-chat-annotation-cancel');
    expect(harness.cancels, 1);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(harness.cancels, 2);
    expect(harness.saves, isEmpty);
  });

  testWidgets('saving an untouched image just leaves', (tester) async {
    final harness = await _pump(tester, await _image(tester));

    await _tap(tester, 'agent-chat-annotation-save');

    expect(harness.cancels, 1);
    expect(harness.saves, isEmpty);
  });

  test('the drawn copy is named as a PNG', () {
    expect(agentChatAnnotatedImageName('screen shot.jpeg'), 'screen shot.png');
    expect(agentChatAnnotatedImageName('diagram.png'), 'diagram.png');
    expect(agentChatAnnotatedImageName(' '), 'Drawing.png');
  });
}
