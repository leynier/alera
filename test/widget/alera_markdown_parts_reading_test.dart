import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_settled_split.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_view.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_find.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_timeline_context.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_timeline_view.dart';
import 'package:alera/src/features/chat_tasks/application/chat_task_providers.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'markdown_part_length.dart';

/// Where [word] starts on screen, in whichever paragraph draws it.
Offset _start(WidgetTester tester, String word) {
  for (final paragraph in tester.renderObjectList<RenderParagraph>(
    find.byWidgetPredicate((widget) => widget is RichText),
  )) {
    final index = paragraph.text.toPlainText().indexOf(word);
    if (index < 0) continue;
    final box = paragraph
        .getBoxesForSelection(
          TextSelection(baseOffset: index, extentOffset: index + 1),
        )
        .first
        .toRect();
    return paragraph.localToGlobal(box.centerLeft + const Offset(1, 0));
  }
  throw StateError('no $word');
}

Map<String, Object?> _item(
  String id,
  String type,
  String text,
  String status,
) => <String, Object?>{
  'itemId': id,
  'turnId': 'turn-1',
  'type': type,
  'status': status,
  'createdAt': '2026-10-12T10:00:00Z',
  'updatedAt': '2026-10-12T10:00:00Z',
  'text': text,
};

void _ignore(String _) {}

void _noop() {}

void main() {
  tearDown(() => debugAleraMarkdownPartLength = aleraMarkdownSettledPartLength);

  testWidgets('a selection across parts stays, and copies, at every update', (
    tester,
  ) async {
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
    Widget view(String data) => MaterialApp(
      theme: buildAleraDarkTheme(),
      home: Scaffold(
        body: SelectionArea(
          child: SingleChildScrollView(
            child: MarkdownPartLength(
              length: 2,
              child: AgentChatMarkdown(data: data),
            ),
          ),
        ),
      ),
    );
    var text =
        'Alpha one.\n\nBeta `two` **bold**.\n\n- item\n\nGamma\n\nDelta f';
    await tester.pumpWidget(view(text));
    final gesture = await tester.startGesture(
      _start(tester, 'lpha'),
      kind: PointerDeviceKind.mouse,
    );
    await tester.pump();
    await gesture.moveTo(_start(tester, 'lta f'));
    await tester.pump();
    await gesture.up();
    await tester.pump();

    for (final added in <String>[
      '',
      ' more',
      ' text.\n\nEps',
      'ilon\n\n```\nx',
    ]) {
      text += added;
      await tester.pumpWidget(view(text));
      await tester.pump();
      await tester.pump();
      copied = null;
      Actions.invoke(
        tester.element(find.byType(AgentChatMarkdown)),
        CopySelectionTextIntent.copy,
      );
      await tester.pump();
      expect(
        copied,
        'lpha one.\n\nBeta two bold.\n\nitem\n\nGamma\n\nDe',
        reason: 'after "$added"',
      );
    }

    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('a selection over links and tables in long text copies the same '
      'words as from the whole text', (tester) async {
    tester.view
      ..physicalSize = const Size(760, 20000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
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
    final blocks = <String>[
      for (var block = 0; block < 100; block += 1)
        switch (block % 5) {
          0 => '## Title $block.',
          1 => 'Text $block. See [link $block](https://a.example) for more.',
          2 => '- item $block.\n- `other` $block.',
          3 =>
            '| cell $block. | b |\n| - | - |\n| c | [d](https://b.example) |',
          _ => 'Words $block. ${'and more words ' * 5}',
        },
    ].join('\n\n');
    const updates = <String>['', ' more', ' [l](https://c.example)', '\n\n- x'];

    // Settled to settled, settled to the changing end, and inside the end.
    for (final (from, to) in <(String, String)>[
      ('Text 1.', 'Words 34.'),
      ('Text 1.', 'Words 94.'),
      ('Words 89.', 'Text 96.'),
    ]) {
      final copies = <bool, List<String?>>{};
      for (final split in <bool>[false, true]) {
        final seen = copies[split] = <String?>[];
        Widget view(String data) => MaterialApp(
          theme: buildAleraDarkTheme(),
          home: Scaffold(
            body: SelectionArea(
              child: SingleChildScrollView(
                child: MarkdownPartLength(
                  length: split
                      ? aleraMarkdownSettledPartLength
                      : markdownInOnePart,
                  child: AgentChatMarkdown(data: data),
                ),
              ),
            ),
          ),
        );
        await tester.pumpWidget(const SizedBox());
        await tester.pumpWidget(view(blocks));
        final gesture = await tester.startGesture(
          _start(tester, from),
          kind: PointerDeviceKind.mouse,
        );
        await tester.pump();
        await gesture.moveTo(_start(tester, to));
        await tester.pump();
        await gesture.up();
        await tester.pump();
        var text = blocks;
        for (final added in updates) {
          text += added;
          await tester.pumpWidget(view(text));
          await tester.pump();
          await tester.pump();
          copied = null;
          Actions.invoke(
            tester.element(find.byType(AgentChatMarkdown)),
            CopySelectionTextIntent.copy,
          );
          await tester.pump();
          expect(tester.takeException(), isNull);
          seen.add(copied);
        }
        await tester.pump(const Duration(seconds: 1));
      }
      // The whole text loses line breaks from the copy when it is parsed again,
      // so the words are compared; settled text keeps the breaks too.
      List<String?> words(bool split) => <String?>[
        for (final copy in copies[split]!) copy?.replaceAll(RegExp(r'\s+'), ''),
      ];
      expect(words(true), words(false), reason: '$from to $to');
      if (to == 'Words 34.') {
        expect(copies[true]!.toSet(), <String?>{copies[false]!.first});
      }
    }
  });

  testWidgets('a screen reader reads a finished answer in one order, streamed '
      'or opened again', (tester) async {
    tester.view
      ..physicalSize = const Size(760, 20000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final text = <String>[
      for (var block = 0; block < 60; block += 1)
        switch (block % 4) {
          0 => '## Title $block',
          1 => 'Text $block with a [link $block](https://a.example) in it.',
          2 => '| cell $block | b |\n| - | - |\n| c | d |',
          _ => 'Words $block. ${'and more words ' * 12}',
        },
    ].join('\n\n');
    String read() => tester.semantics
        .simulatedAccessibilityTraversal()
        .map((node) => node.label)
        .join(' ')
        .replaceAll(RegExp(r'\s+'), ' ')
        .trim();
    Widget view(String data, Object opened) => MaterialApp(
      theme: buildAleraDarkTheme(),
      home: Scaffold(
        body: AgentChatMarkdown(key: ValueKey<Object>(opened), data: data),
      ),
    );

    for (var end = 200; end < text.length; end += 400) {
      await tester.pumpWidget(view(text.substring(0, end), 'streamed'));
    }
    await tester.pumpWidget(view(text, 'streamed'));
    final streamed = read();
    await tester.pumpWidget(view(text, 'opened'));
    expect(read(), streamed);

    // Every block once, and the parts from first to last.
    for (var block = 0; block < 60; block += 1) {
      final name = switch (block % 4) {
        0 => 'Title $block',
        1 => 'link $block',
        2 => 'cell $block',
        _ => 'Words $block.',
      };
      expect(
        RegExp('${RegExp.escape(name)}(?![0-9])').allMatches(streamed),
        hasLength(1),
        reason: name,
      );
    }
    expect(streamed.indexOf('link 1 '), lessThan(streamed.indexOf('Title 56')));
  });

  testWidgets('the reader stays in place, and find works, while it streams', (
    tester,
  ) async {
    final container = ProviderContainer(
      overrides: [
        chatTasksSupportedProvider.overrideWith((ref) async => false),
      ],
    );
    addTearDown(container.dispose);
    final controller = AgentChatFindController();
    addTearDown(controller.dispose);

    String answer(int blocks) => <String>[
      for (var block = 0; block < blocks; block += 1)
        'Block $block says something.\n\n',
    ].join();
    Future<void> show(String text, {String status = 'in_progress'}) async {
      final projection = AgentChatTimelineProjection.build(
        AgentChatThread.fromSnapshot(
          AgentChatSnapshot.fromJson(<String, Object?>{
            'chatId': 'chat-1',
            'workspaceId': 'ws-1',
            'cursor': 1,
            'session': <String, Object?>{'status': 'running'},
            'items': <Object?>[
              _item('u1', 'user_message', 'Question', 'completed'),
              _item('a1', 'assistant_message', text, status),
            ],
            'pendingRequests': <Object?>[],
          }),
        ),
      );
      controller.updateProjection(projection);
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            theme: buildAleraDarkTheme(),
            home: Scaffold(
              body: AgentChatFindScope(
                controller: controller,
                child: AgentChatTimelineView(
                  projection: projection,
                  actions: const AgentChatTimelineActions(
                    chatId: 'chat-1',
                    onRetrySend: _ignore,
                    onEditSend: _ignore,
                    onOpenLink: _ignore,
                    onOpenFile: _ignore,
                    onImplementPlan: _noop,
                  ),
                  workspacePath: '/work',
                  canLoadEarlier: false,
                  loadingEarlier: false,
                  onLoadEarlier: _noop,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump();
    }

    await show(answer(60));
    final view = tester.state(find.byType(AleraMarkdownView).last);
    await tester.drag(
      find.byKey(const ValueKey<String>('agent-chat-timeline')),
      const Offset(0, 700),
    );
    await tester.pump(const Duration(seconds: 1));
    final place = _start(tester, 'Block 30 ');
    for (var blocks = 61; blocks < 70; blocks += 1) {
      await show('${answer(blocks)}Block');
      expect(_start(tester, 'Block 30 '), place, reason: '$blocks blocks');
    }

    controller
      ..open()
      ..setQuery('Block 69');
    expect(controller.matchCount, 0);
    await show(answer(70));
    expect(controller.matchCount, 1);
    controller.next();
    await tester.pump();
    final target = controller.activeTarget.value;
    expect(target, isNotNull);
    await show(answer(71));
    expect(controller.activeTarget.value, target);

    // The end changes nothing the reader sees, and builds no new view.
    final before = _start(tester, 'Block 65 ');
    await show(answer(71), status: 'completed');
    expect(controller.activeTarget.value, target);
    expect(_start(tester, 'Block 65 '), before);
    expect(tester.state(find.byType(AleraMarkdownView).last), same(view));
    await tester.pumpWidget(const SizedBox());
  });
}
