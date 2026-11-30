import 'dart:io';
import 'dart:typed_data';

import 'package:alera_agent_chat/alera_agent_chat.dart';

import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_image_viewer.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_message_attachments.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

// A 1x1 transparent PNG.
final Uint8List _png = Uint8List.fromList(<int>[
  0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, //
  0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
  0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00,
  0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
  0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
  0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
]);

AgentChatViewerImage _image(String name) => AgentChatViewerImage(
  image: MemoryImage(_png),
  name: name,
  bytes: () async => _png,
);

void main() {
  testWidgets('pages through a message\'s images and saves or shares one', (
    tester,
  ) async {
    final saved = <String>[];
    final shared = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showAgentChatImageViewer(
              context,
              images: <AgentChatViewerImage>[
                _image('first.png'),
                _image('second.png'),
              ],
              initialIndex: 1,
              save: (bytes, name) async => saved.add(name),
              share: (bytes, name, _) async => shared.add(name),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.text('2 of 2'), findsOneWidget);

    await tester.fling(find.byType(PageView), const Offset(600, 0), 2000);
    await tester.pumpAndSettle();
    expect(find.text('1 of 2'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-image-save')),
    );
    await tester.pumpAndSettle();
    expect(saved, <String>['first.png']);
    expect(find.text('Image saved'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-image-share')),
    );
    await tester.pumpAndSettle();
    expect(shared, <String>['first.png']);

    await tester.longPress(find.byType(InteractiveViewer).first);
    await tester.pumpAndSettle();
    expect(find.text('Save Image'), findsWidgets);
    expect(find.text('Share Image'), findsWidgets);
  });

  testWidgets('a failed save says so', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showAgentChatImageViewer(
              context,
              images: <AgentChatViewerImage>[_image('only.png')],
              save: (_, _) async => throw StateError('denied'),
              share: (_, _, _) async {},
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.text('only.png'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-image-save')),
    );
    await tester.pumpAndSettle();
    expect(find.text('The image could not be saved.'), findsOneWidget);
  });

  test('names and types images from their bytes', () {
    expect(agentChatImageMimeType(_png), 'image/png');
    expect(
      agentChatImageMimeType(Uint8List.fromList(<int>[0xFF, 0xD8, 0xFF, 0])),
      'image/jpeg',
    );
    expect(agentChatImageMimeType(Uint8List(2)), isNull);
    expect(
      agentChatImageFileName('/tmp/out/My Shot.jpeg', _png),
      'My Shot.png',
    );
    expect(agentChatImageBaseName('../a?b.png'), 'a_b');
    expect(agentChatImageBaseName('  '), 'alera-image');
  });

  test('lists the remote images of a message in order', () {
    expect(
      agentChatMarkdownImageUrls(
        '![a](https://x.test/a.png) text ![b](<https://x.test/b.png>) '
        '![local](/tmp/c.png)',
      ),
      <String>['https://x.test/a.png', 'https://x.test/b.png'],
    );
  });

  testWidgets('a sent image tile opens the pager over the message images', (
    tester,
  ) async {
    final dir = Directory.systemTemp.createTempSync('alera-viewer');
    addTearDown(() => dir.deleteSync(recursive: true));
    final first = File('${dir.path}/one.png')..writeAsBytesSync(_png);
    final second = File('${dir.path}/two.png')..writeAsBytesSync(_png);
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          home: Scaffold(
            body: AgentChatMessageAttachmentsView(
              attachments: <AgentChatAttachment>[
                AgentChatAttachment(
                  type: .image,
                  name: 'one.png',
                  localSourcePath: first.path,
                ),
                AgentChatAttachment(
                  type: .image,
                  name: 'two.png',
                  localSourcePath: second.path,
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.runAsync(
      () =>
          tester.tap(find.byKey(const ValueKey<String>('agent-chat-media-1'))),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await tester.pumpAndSettle();
    expect(find.text('2 of 2'), findsOneWidget);
  });
}
