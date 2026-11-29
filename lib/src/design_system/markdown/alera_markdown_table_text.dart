import 'package:flutter/painting.dart';

/// The text formats a Markdown table copies as.
enum AleraTableCopyFormat {
  markdown('Copy as Markdown'),
  tsv('Copy as TSV'),
  csv('Copy as CSV'),
  aligned('Copy as Aligned Text');

  AleraTableCopyFormat(this.label);

  final String label;
}

/// A Markdown table's cells as written, header row first, with each
/// column's alignment.
final class const AleraMarkdownTableData({
  required final List<List<String>> rows,
  required final List<TextAlign> alignments,
  final bool hasHeader = true,
}) {
  int get columnCount => alignments.length;

  String cell(int row, int column) {
    final cells = rows[row];
    return column < cells.length ? cells[column].trim() : '';
  }
}

/// [table] as text in [format]. Markdown keeps the cells as written; the
/// other formats drop inline Markdown and keep a link's name.
String aleraMarkdownTableText(
  AleraMarkdownTableData table,
  AleraTableCopyFormat format,
) => switch (format) {
  AleraTableCopyFormat.markdown => _markdown(table),
  AleraTableCopyFormat.tsv => _delimited(table, '\t', _tsvCell),
  AleraTableCopyFormat.csv => _delimited(table, ',', _csvCell),
  AleraTableCopyFormat.aligned => _aligned(table),
};

String _markdown(AleraMarkdownTableData table) {
  final columns = table.columnCount;
  String row(List<String> cells) => '| ${cells.join(' | ')} |';
  final lines = <String>[];
  for (var index = 0; index < table.rows.length; index += 1) {
    lines.add(
      row(<String>[
        for (var column = 0; column < columns; column += 1)
          _oneLine(table.cell(index, column))
              .replaceAll(RegExp(r'(?<!\\)\|'), r'\|'),
      ]),
    );
    if (index == 0) {
      lines.add(
        row(<String>[
          for (final alignment in table.alignments)
            switch (alignment) {
              TextAlign.center => ':---:',
              TextAlign.right => '---:',
              _ => '---',
            },
        ]),
      );
    }
  }
  return lines.join('\n');
}

String _delimited(
  AleraMarkdownTableData table,
  String separator,
  String Function(String) escape,
) => <String>[
  for (var index = 0; index < table.rows.length; index += 1)
    <String>[
      for (var column = 0; column < table.columnCount; column += 1)
        escape(aleraMarkdownPlainText(table.cell(index, column))),
    ].join(separator),
].join('\n');

String _tsvCell(String text) => text.replaceAll(RegExp(r'[\t\r\n]+'), ' ');

String _csvCell(String text) {
  if (!text.contains(RegExp('[",\r\n]'))) return text;
  return '"${text.replaceAll('"', '""')}"';
}

/// Space-padded columns that line up in a monospaced chat, with a dashed
/// rule under the header.
String _aligned(AleraMarkdownTableData table) {
  final columns = table.columnCount;
  final cells = <List<String>>[
    for (var index = 0; index < table.rows.length; index += 1)
      <String>[
        for (var column = 0; column < columns; column += 1)
          _oneLine(aleraMarkdownPlainText(table.cell(index, column))),
      ],
  ];
  final widths = List<int>.generate(columns, (column) {
    var width = 0;
    for (final row in cells) {
      if (row[column].length > width) width = row[column].length;
    }
    return width;
  });
  String pad(String text, int column) {
    final gap = widths[column] - text.length;
    return switch (table.alignments[column]) {
      TextAlign.right => '${' ' * gap}$text',
      TextAlign.center => '${' ' * (gap ~/ 2)}$text${' ' * (gap - gap ~/ 2)}',
      _ => '$text${' ' * gap}',
    };
  }

  final lines = <String>[];
  for (var index = 0; index < cells.length; index += 1) {
    lines.add(
      <String>[
        for (var column = 0; column < columns; column += 1)
          pad(cells[index][column], column),
      ].join('  ').trimRight(),
    );
    if (index == 0 && table.hasHeader) {
      lines.add(<String>[for (final width in widths) '-' * width].join('  '));
    }
  }
  return lines.join('\n');
}

String _oneLine(String text) => text.replaceAll(RegExp(r'\s*\n\s*'), ' ');

/// [markdown] without inline Markdown: a link keeps its name, emphasis and
/// code keep their text, and `<br>` becomes a space.
String aleraMarkdownPlainText(String markdown) {
  var text = markdown
      .replaceAll(RegExp(r'<br\s*/?>', caseSensitive: false), ' ')
      .replaceAllMapped(
        RegExp(r'!?\[([^\]]*)\]\([^)]*\)'),
        (match) => match[1]!,
      )
      .replaceAllMapped(RegExp('`([^`]*)`'), (match) => match[1]!);
  for (final pattern in <RegExp>[
    RegExp(r'\*\*(.+?)\*\*'),
    RegExp(r'__(.+?)__'),
    RegExp(r'~~(.+?)~~'),
    RegExp(r'(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])'),
    RegExp(r'(?<![\w_])_(?!\s)(.+?)(?<!\s)_(?![\w_])'),
  ]) {
    text = text.replaceAllMapped(pattern, (match) => match[1]!);
  }
  return text.replaceAllMapped(
    RegExp(r'\\([\\`*_{}\[\]()#+\-.!|~])'),
    (match) => match[1]!,
  );
}
