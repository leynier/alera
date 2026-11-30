import 'dart:io';
import 'dart:ui' as ui;

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_composer_controls.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_controller.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const AgentChatComposerSettings _settings = AgentChatComposerSettings(
  provider: 'codex',
  providerInstanceId: 'codex',
  session: AgentChatSession(status: AgentChatSessionStatus.ready),
  providers: <AgentChatProviderInstance>[],
  canSwitchProvider: true,
  configuring: false,
  catalog: AgentChatCatalogState.loading,
);

const ValueKey<String> _open = ValueKey<String>(
  'terminal-composer-attachment-open-attachment-0',
);
const ValueKey<String> _draw = ValueKey<String>(
  'terminal-composer-image-preview-draw',
);
const ValueKey<String> _surface = ValueKey<String>(
  'agent-chat-image-annotation-surface',
);

final class _Harness {
  _Harness(this.original);

  final String original;
  final TerminalComposerController composer = TerminalComposerController();
  final List<List<AgentChatAttachment>> sent = <List<AgentChatAttachment>>[];

  Widget build({bool canSend = true}) => MaterialApp(
    theme: buildAleraDarkTheme(),
    home: Scaffold(
      body: Align(
        alignment: Alignment.bottomCenter,
        child: AgentChatComposer(
          controller: composer,
          workspaceId: 'ws-1',
          chatId: 'chat-1',
          settings: _settings,
          usage: const AgentChatUsage(),
          canSend: canSend,
          canSteer: false,
          canAttach: true,
          busy: false,
          canInterrupt: false,
          interrupting: false,
          hintText: 'Message the agent',
          promptHistory: () => const <String>[],
          onSend: (_, attachments, {steer = false}) {
            sent.add(attachments);
            return true;
          },
          onInterrupt: () {},
          onConfigure: (_) {},
          onChoose: (_, _) {},
          onOpenFile: (_) {},
        ),
      ),
    ),
  );
}

/// Real time passes for file and engine work, and each pump flushes the
/// callbacks it queued in the test zone.
Future<void> _settle(WidgetTester tester, bool Function() done) async {
  for (var attempt = 0; attempt < 150 && !done(); attempt += 1) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 20)),
    );
    await tester.pump();
  }
  expect(done(), isTrue);
  await tester.pump();
}

Future<_Harness> _pump(WidgetTester tester, {bool canSend = true}) async {
  final path = (await tester.runAsync(() async {
    final image = await createTestImage(width: 64, height: 48, cache: false);
    final png = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    final directory = await Directory.systemTemp.createTemp('alera-test-');
    // The bytes are a PNG; the name checks the drawn copy turns into one.
    final file = File('${directory.path}/shot.jpg');
    await file.writeAsBytes(png!.buffer.asUint8List());
    return file.path;
  }))!;
  addTearDown(() => File(path).parent.deleteSync(recursive: true));
  final harness = _Harness(path);
  addTearDown(harness.composer.dispose);
  harness.composer.addPathAttachment(path, localSource: true);
  await tester.pumpWidget(harness.build(canSend: canSend));
  await tester.tap(find.byKey(_open));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
  return harness;
}

Future<void> _startDrawing(WidgetTester tester) async {
  await tester.tap(find.byKey(_draw));
  await _settle(tester, () => find.byKey(_surface).evaluate().isNotEmpty);
  await tester.dragFrom(
    tester.getCenter(find.byKey(_surface)) - const Offset(30, 0),
    const Offset(60, 20),
  );
  await tester.pump();
}

void main() {
  testWidgets('a saved drawing replaces the attachment before sending', (
    tester,
  ) async {
    final harness = await _pump(tester);
    await _startDrawing(tester);

    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-annotation-save')),
    );
    await _settle(
      tester,
      () => harness.composer.attachments.single.path != harness.original,
    );
    final drawn = harness.composer.attachments.single;
    addTearDown(() => File(drawn.path).parent.deleteSync(recursive: true));

    expect(drawn.id, 'attachment-0');
    expect(drawn.displayName, 'shot.png');
    expect(drawn.localSourcePath, drawn.path);
    expect(File(drawn.path).existsSync(), isTrue);
    expect(File(harness.original).existsSync(), isTrue);
    // The preview stays open on the drawn image.
    expect(find.byKey(_surface), findsNothing);
    expect(find.byKey(_draw), findsOneWidget);

    await tester.tap(
      find.byKey(
        const ValueKey<String>('terminal-composer-image-preview-close'),
      ),
    );
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.byType(TextField));
    await tester.enterText(find.byType(TextField), 'Look at this');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();

    final attachment = harness.sent.single.single;
    expect(attachment.path, drawn.path);
    expect(attachment.localSourcePath, drawn.path);
    expect(attachment.name, 'shot.png');
    expect(attachment.attachmentId, isNull);
  });

  testWidgets('Cancel keeps the original attachment and the preview', (
    tester,
  ) async {
    final harness = await _pump(tester);
    await _startDrawing(tester);

    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-annotation-cancel')),
    );
    await tester.pump();

    expect(harness.composer.attachments.single.path, harness.original);
    expect(find.byKey(_surface), findsNothing);
    expect(find.byKey(_draw), findsOneWidget);
  });

  testWidgets('Escape cancels the drawing before it closes the preview', (
    tester,
  ) async {
    final harness = await _pump(tester);
    await _startDrawing(tester);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();

    expect(harness.composer.attachments.single.path, harness.original);
    expect(find.byKey(_surface), findsNothing);
    expect(
      find.byKey(const ValueKey<String>('terminal-composer-image-preview')),
      findsOneWidget,
    );
  });

  testWidgets('a composer that cannot send offers no drawing', (tester) async {
    await _pump(tester, canSend: false);

    expect(
      find.byKey(const ValueKey<String>('terminal-composer-image-preview')),
      findsOneWidget,
    );
    expect(find.byKey(_draw), findsNothing);
  });
}
