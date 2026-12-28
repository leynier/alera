import 'dart:math';

import 'package:alera/src/design_system/markdown/alera_markdown_settled_split.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:gpt_markdown/gpt_markdown.dart';

/// The text of [markdown] cut at every settled cut.
List<String> _parts(String markdown) {
  final text = aleraMarkdownNormalized(markdown);
  final cuts = <int>[0, ...aleraMarkdownSettledCuts(text), text.length];
  return <String>[
    for (var index = 1; index < cuts.length; index += 1)
      text.substring(cuts[index - 1], cuts[index]),
  ];
}

/// The blocks and the text between them as the parser finds them.
List<String> _tokens(String text) {
  final tokens = <String>[];
  text.splitMapJoin(
    RegExp(
      MarkdownComponent.globalComponents
          .map((component) => component.exp.pattern)
          .join('|'),
      multiLine: true,
      dotAll: true,
    ),
    onMatch: (match) {
      tokens.add('block ${match[0]}');
      return '';
    },
    onNonMatch: (plain) {
      if (plain.isNotEmpty) tokens.add('plain $plain');
      return '';
    },
  );
  return tokens;
}

void main() {
  group('cuts wherever the rule allows', () {
    setUp(() => debugAleraMarkdownPartLength = 2);
    tearDown(
      () => debugAleraMarkdownPartLength = aleraMarkdownSettledPartLength,
    );

    test('after the blank lines between blocks', () {
      expect(_parts('# One\n\nTwo\n\n\n- three\n- four\n\nfive'), <String>[
        '# One\n\n',
        'Two\n\n\n',
        '- three\n- four\n\n',
        'five',
      ]);
      expect(_parts('One\r\n\r\nTwo\n\n'), <String>['One\n\n', 'Two']);
    });

    test('never at a blank line with spaces in it', () {
      expect(_parts('One\n \nTwo'), <String>['One\n \nTwo']);
    });

    test('never inside a code fence, closed or open', () {
      expect(_parts('```\na\n\nb\n```\n\nafter'), <String>[
        '```\na\n\nb\n```\n\n',
        'after',
      ]);
      expect(_parts('```\na\n\nb\n\nc'), <String>['```\na\n\nb\n\nc']);
      // The parser closes a fence only on a line that ends there.
      const unclosed = '```\na\n\nb\n```text\n\nc';
      expect(_parts(unclosed), <String>[unclosed]);
    });

    test('never inside display math', () {
      expect(_parts('\\[\na\n\nb\n\\]\n\nafter'), <String>[
        '\\[\na\n\nb\n\\]\n\n',
        'after',
      ]);
    });

    test('never after display math that is still open', () {
      expect(_parts('One\n\nTwo \\[ x\n\nThree\n\nFour'), <String>[
        'One\n\n',
        'Two \\[ x\n\nThree\n\nFour',
      ]);
      // Indented, it is a block of its own until the math closes.
      expect(_parts('One\n\n  \\[ x\n\nThree\n\nFour'), <String>[
        'One\n\n',
        '  \\[ x\n\nThree\n\nFour',
      ]);
    });

    test('a cut stays right whatever arrives later', () {
      const fragments = <String>[
        'words',
        '**b',
        'b**',
        '`t',
        r'\[',
        r'  \[',
        r'\]',
        r'\( x',
        '```',
        '```dart', //
        '~~~', '- item', '  - nested', '1. one', '> quote', '| a | b |',
        '| - | - |', '# Title', '---', '[1]: http://x.y', '<u>', '    ```',
      ];
      const breaks = <String>['\n\n', '\n\n', '\n', '\n\n\n', '\n \n', '\r\n'];
      final random = Random(18);
      for (var document = 0; document < 400; document += 1) {
        final buffer = StringBuffer();
        for (var block = 0; block < 4 + random.nextInt(10); block += 1) {
          buffer
            ..write(fragments[random.nextInt(fragments.length)])
            ..write(breaks[random.nextInt(breaks.length)]);
        }
        final markdown = '$buffer';
        final cuts = <int>[];
        for (var end = 0; end < markdown.length;) {
          end = min(markdown.length, end + 1 + random.nextInt(9));
          final text = aleraMarkdownNormalized(markdown.substring(0, end));
          cuts.addAll(
            aleraMarkdownSettledCuts(text, start: cuts.isEmpty ? 0 : cuts.last),
          );
          final offsets = <int>[0, ...cuts, text.length];
          expect(
            <String>[
              for (var index = 1; index < offsets.length; index += 1)
                ..._tokens(text.substring(offsets[index - 1], offsets[index])),
            ],
            _tokens(text),
            reason: 'cuts $cuts of ${Uri.encodeComponent(text)}',
          );
        }
        // Read at once, the same text has the same parts.
        expect(
          aleraMarkdownSettledCuts(aleraMarkdownNormalized(markdown)),
          cuts,
          reason: Uri.encodeComponent(markdown),
        );
      }
    });
  });

  test('a short document stays whole and a long one has few parts', () {
    final short = 'A line.\n\n' * 200;
    expect(short.length, lessThan(aleraMarkdownSettledPartLength));
    expect(_parts(short), hasLength(1));

    final parts = _parts('A line.\n\n' * 4000);
    expect(parts.length, inInclusiveRange(15, 18));
    for (final part in parts.take(parts.length - 1)) {
      expect(part.length, lessThan(aleraMarkdownSettledPartLength + 16));
    }
  });
}
