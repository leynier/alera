import 'package:alera/src/design_system/markdown/alera_markdown_table_text.dart';
import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

const AleraMarkdownTableData _table = AleraMarkdownTableData(
  rows: <List<String>>[
    <String>[' Name ', ' Count ', ' Note '],
    <String>['[alera](https://alera.dev)', '12', '**bold**, "quoted"'],
    <String>['`cli`', '3', 'tab\there'],
  ],
  alignments: <TextAlign>[TextAlign.left, TextAlign.right, TextAlign.center],
);

void main() {
  test('Markdown keeps the cells and the alignment row', () {
    expect(
      aleraMarkdownTableText(_table, AleraTableCopyFormat.markdown),
      '| Name | Count | Note |\n'
      '| --- | ---: | :---: |\n'
      '| [alera](https://alera.dev) | 12 | **bold**, "quoted" |\n'
      '| `cli` | 3 | tab\there |',
    );
  });

  test('TSV keeps link names and flattens tabs', () {
    expect(
      aleraMarkdownTableText(_table, AleraTableCopyFormat.tsv),
      'Name\tCount\tNote\n'
      'alera\t12\tbold, "quoted"\n'
      'cli\t3\ttab here',
    );
  });

  test('CSV quotes cells with commas or quotes', () {
    expect(
      aleraMarkdownTableText(_table, AleraTableCopyFormat.csv),
      'Name,Count,Note\n'
      'alera,12,"bold, ""quoted"""\n'
      'cli,3,tab\there',
    );
  });

  test('aligned text pads each column to its alignment', () {
    expect(
      aleraMarkdownTableText(
        const AleraMarkdownTableData(
          rows: <List<String>>[
            <String>['Name', 'N', 'Mid'],
            <String>['*alera*', '12', 'x'],
          ],
          alignments: <TextAlign>[
            TextAlign.left,
            TextAlign.right,
            TextAlign.center,
          ],
        ),
        AleraTableCopyFormat.aligned,
      ),
      'Name    N  Mid\n'
      '-----  --  ---\n'
      'alera  12   x',
    );
  });

  test('plain text drops inline Markdown', () {
    expect(
      aleraMarkdownPlainText(r'~~old~~ __new__ _it_ snake_case a\|b<br>c'),
      'old new it snake_case a|b c',
    );
  });
}
