import 'dart:io';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_settled_split.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_view.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'markdown_part_length.dart';
import 'markdown_render_snapshot.dart';

final GlobalKey _whole = GlobalKey();
final GlobalKey _split = GlobalKey();

/// The same text drawn as one paragraph and in parts, one above the other. A
/// new [opened] builds the second view again, as opening the chat does.
Widget _both(
  String data, {
  double scale = 1,
  double? width,
  ThemeData? theme,
  Object opened = 0,
}) => MaterialApp(
  theme: theme ?? buildAleraDarkTheme(),
  themeAnimationDuration: Duration.zero,
  home: Scaffold(
    body: MediaQuery.withClampedTextScaling(
      minScaleFactor: scale,
      maxScaleFactor: scale,
      child: SingleChildScrollView(
        child: SizedBox(
          width: width,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              RepaintBoundary(
                key: _whole,
                child: MarkdownPartLength(
                  length: markdownInOnePart,
                  child: AgentChatMarkdown(data: data),
                ),
              ),
              RepaintBoundary(
                key: _split,
                child: MarkdownPartLength(
                  length: 2,
                  child: AgentChatMarkdown(
                    key: ValueKey<Object>(opened),
                    data: data,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  ),
);

RenderRepaintBoundary _box(GlobalKey key) =>
    key.currentContext!.findRenderObject()! as RenderRepaintBoundary;

void _expectSamePicture(String reason) => expect(
  markdownRenderDifference(_box(_split), _box(_whole)),
  isNull,
  reason: reason,
);

Future<Uint8List> _pixels(GlobalKey key) async {
  final image = await _box(key).toImage();
  final bytes = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
  image.dispose();
  return bytes!.buffer.asUint8List();
}

int _parts() => find
    .descendant(
      of: find.byKey(_split),
      matching: find.byWidgetPredicate(
        (widget) => '${widget.runtimeType}' == '_MarkdownPart',
      ),
    )
    .evaluate()
    .length;

const Map<String, String> _shapes = <String, String>{
  'headings and emphasis': '# One\n\nText with **bold**, *it*, `code` and ~~old~~.\n\n###### Six\n\nEnd.',
  'loose and tight lists':
      '- a\n- b\n\n- c\n\n  d stays\n\n- e\n  - f\n\n    - g\n\n* h\n\nEnd.',
  'numbered list around a code block': '1. one\n\n```sh\nmake\n\nmake test\n```\n\n2. two\n\n   more\n\n3. three\n\nEnd.',
  'open code fence':
      'Run:\n\n```dart\nfinal a = 1;\n\n\nfinal b = 2;\n\n// end',
  'fences of other kinds':
      '~~~\nx\n\ny\n~~~\n\n````\n```\n\nz\n```\n````\n\n```\n```\n\nEnd.',
  'growing table': 'T:\n\n| a | b |\n| :-: | --: |\n| 1 | **2** |\n| 3 | `4` |\n\nEnd.\n\n| c |\n',
  'references defined later': 'See [docs][1] and [2].\n\nMore [text].\n\n[1]: https://a.example/x\n[2]: b\n\n[text]: c',
  'quotes': '> a\n> b\n\n> - c\n>\n> d\n\n>\n\nEnd.\n\n> ```\n> e\n> ```\n\nF.',
  'html':
      '<div>\n\n<u>under\n\nstill</u>\n\n<b>x</b>\n\n<!-- a\n\nb -->\n\nEnd.',
  'math across blocks': 'A \$x\$ costs \$5.\n\n\$\$\na\n\nb\n\$\$\n\nB\n\n\\[ c\n\nd \\]\n\nE \$\$ open\n\nF\n\ng \$\$ h',
  'right-to-left': 'مرحبا `code` بالعالم [1] و [2]\n\n- שלום **עולם**\n\nabc עברית 123\n\nEnd.',
  'unclosed marks':
      '**open\n\nclose** `tick\n\ntick` [a](b\n\nc) \\( x\n\ny \\)',
  'line ends': 'a\r\n\r\nb\r\rc\r\n \r\nd\n\r\ne \n\n\n\n f\n\n  - g',
  'images, rules and boxes': '![x](http://a.example/i.png)\n\n---\n\n- [ ] t\n\n[x] d\n\n( ) r\n\nText ---\n\nEnd.',
  'emoji': 'Family 👩‍👩‍👧 and 🇪🇸\n\n👍🏽\n\nEnd 👩‍👩‍👧.',
};

void main() {
  // The app's fonts: the test font draws other edges at a fraction of a pixel.
  setUpAll(() async {
    for (final (family, file) in <(String, String)>[
      ('Inter', 'Inter-Variable.ttf'),
      ('JetBrains Mono', 'JetBrainsMono-Variable.ttf'),
    ]) {
      final bytes = File('assets/fonts/$file').readAsBytesSync();
      final loader = FontLoader(family)
        ..addFont(Future<ByteData>.value(ByteData.sublistView(bytes)));
      await loader.load();
    }
  });
  tearDown(() => debugAleraMarkdownPartLength = aleraMarkdownSettledPartLength);

  void useView(WidgetTester tester, Size size) {
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  for (final MapEntry(key: name, value: markdown) in _shapes.entries) {
    testWidgets('$name look the same at every character', (tester) async {
      useView(tester, const Size(420, 3000));
      var mostParts = 0;
      final characters = markdown.runes.map(String.fromCharCode).toList();
      for (var end = 1; end <= characters.length; end += 1) {
        await tester.pumpWidget(_both(characters.take(end).join()));
        _expectSamePicture('after $end characters');
        mostParts = max(mostParts, _parts());
      }
      expect(mostParts, greaterThan(1));
      expect(
        await tester.runAsync(() => _pixels(_split)),
        await tester.runAsync(() => _pixels(_whole)),
      );

      // Opened again, the finished text has the same parts and picture.
      final parts = _parts();
      await tester.pumpWidget(_both(markdown, opened: 1));
      expect(_parts(), parts);
      _expectSamePicture('opened again');
    });
  }

  testWidgets('random documents look the same at every update', (tester) async {
    useView(tester, const Size(420, 3000));
    final blocks = _shapes.values.expand((shape) => shape.split('\n')).toList();
    final random = Random(18);
    for (var document = 0; document < 40; document += 1) {
      final markdown = <String>[
        for (var line = 0; line < 14; line += 1)
          '${blocks[random.nextInt(blocks.length)]}'
              '${const <String>['\n', '\n\n', '\n\n', '\r\n\r\n'][random.nextInt(4)]}',
      ].join();
      final runes = markdown.runes.toList();
      for (var end = 0; end < runes.length;) {
        end = min(runes.length, end + 1 + random.nextInt(30));
        await tester.pumpWidget(
          _both(String.fromCharCodes(runes.take(end)), scale: 1.3),
        );
        _expectSamePicture('document $document after $end characters');
      }
    }
  });

  testWidgets('an update parses the end of a long text, not all of it', (
    tester,
  ) async {
    useView(tester, const Size(700, 900));
    var parsed = 0;
    Widget view(String data, {Object opened = 0}) => MaterialApp(
      theme: buildAleraDarkTheme(),
      home: SingleChildScrollView(
        child: AleraMarkdownView(
          key: ValueKey<Object>(opened),
          data: data,
          // Called once for each image each time its block is parsed.
          imageBuilder: (context, source, width, height) {
            parsed += 1;
            return const SizedBox.square(dimension: 8);
          },
        ),
      ),
    );
    String text(int blocks) => <String>[
      for (var block = 0; block < blocks; block += 1)
        '![i](b$block) Paragraph $block says what changed in a few words.\n\n'
            '${const <String>['## Title\n\n', '- `one`\n- [two](https://a.example)\n\n', '| a | b |\n| - | - |\n| c | d |\n\n', '> quote\n\n'][block % 4]}',
    ].join();

    for (final blocks in <int>[200, 800]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(view(text(blocks)));
      parsed = 0;
      for (var update = 1; update <= 100; update += 1) {
        await tester.pumpWidget(view(text(blocks + update)));
      }
      // About 25 images fill a part, so at most two parts are parsed an update.
      expect(parsed, lessThan(100 * 70), reason: '$blocks blocks');

      parsed = 0;
      await tester.pumpWidget(view(text(blocks + 100)));
      expect(parsed, 0, reason: 'nothing changed, as when the answer finishes');

      await tester.pumpWidget(view(text(blocks + 100), opened: 1));
      expect(parsed, blocks + 100, reason: 'opened again, parsed once');
    }
  });

  testWidgets('replaced and shortened text is drawn again', (tester) async {
    useView(tester, const Size(420, 3000));
    const first = 'One\n\nTwo\n\nThree\n\nFour';
    for (final text in <String>[
      first,
      'One\n\nTwo\n\nThr',
      'One\n\nTwo\n\n',
      first,
      'One\n\nTwi\n\nThree\n\nFour',
      first,
      'One\n\n\nTwo\n\nThree',
      first,
      'Zero',
      '',
      first,
      // The last update can rewrite the end and arrive with it.
      'One\n\nTwo\n\nThree, all of it.\n\nDone',
    ]) {
      await tester.pumpWidget(_both(text));
      _expectSamePicture(text);
    }
  });

  testWidgets('another theme, text size and width draw every part again', (
    tester,
  ) async {
    useView(tester, const Size(700, 3000));
    final theme = buildAleraDarkTheme();
    final larger = theme.copyWith(
      textTheme: theme.textTheme.copyWith(
        bodyMedium: theme.textTheme.bodyMedium?.copyWith(fontSize: 18),
      ),
    );
    final markdown = _shapes.values.join('\n\n');
    await tester.pumpWidget(_both(markdown));
    final parts = _parts();
    expect(parts, greaterThan(10));
    final heights = <double>{_box(_split).size.height};
    for (final (name, view) in <(String, Widget)>[
      ('theme', _both(markdown, theme: larger)),
      ('text size', _both(markdown, theme: larger, scale: 1.3)),
      ('width', _both(markdown, theme: larger, scale: 1.3, width: 260)),
    ]) {
      await tester.pumpWidget(view);
      await tester.pump();
      _expectSamePicture(name);
      expect(_parts(), parts);
      expect(heights.add(_box(_split).size.height), isTrue, reason: name);
    }
  });

  testWidgets('a settled block and the first one keep their state', (
    tester,
  ) async {
    useView(tester, const Size(420, 3000));
    Widget view(String data) => MaterialApp(
      theme: buildAleraDarkTheme(),
      home: SingleChildScrollView(
        child: MarkdownPartLength(
          length: 2,
          child: AleraMarkdownView(
            data: data,
            codeBuilder: (context, language, code, closed) => _Counter(code),
          ),
        ),
      ),
    );
    const start = '```\na\n```\n\ntext';
    await tester.pumpWidget(view(start));
    final block = tester.state(find.byType(_Counter));
    await tester.pumpWidget(view('$start grows\n\n```\nb\n```\n\nend'));
    expect(tester.state(find.byType(_Counter).first), same(block));
  });
}

class const _Counter(final String code) extends StatefulWidget {
  @override
  State<_Counter> createState() => _CounterState();
}

class _CounterState extends State<_Counter> {
  @override
  Widget build(BuildContext context) => Text(widget.code);
}
