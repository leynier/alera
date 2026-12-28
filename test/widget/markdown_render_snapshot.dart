import 'package:flutter/rendering.dart';

/// One run of characters with its style, or one box that is not a paragraph.
typedef _Drawn = ({String what, List<Rect> where});

/// The first difference between what [actual] and [expected] draw, or null.
/// Two trees that split the same document into different paragraphs are equal
/// when every character and box has the same look and place.
String? markdownRenderDifference(RenderBox actual, RenderBox expected) {
  if (!_near(Offset.zero & actual.size, Offset.zero & expected.size)) {
    return 'size ${actual.size} instead of ${expected.size}';
  }
  final found = _drawn(actual);
  final wanted = _drawn(expected);
  for (var index = 0; index < wanted.length; index += 1) {
    if (index >= found.length) return 'missing ${wanted[index]}';
    final (one, other) = (found[index], wanted[index]);
    if (one.what != other.what || one.where.length != other.where.length) {
      return '$one instead of $other';
    }
    for (var box = 0; box < one.where.length; box += 1) {
      if (!_near(one.where[box], other.where[box])) {
        return '$one instead of $other';
      }
    }
  }
  return found.length == wanted.length ? null : 'added ${found[wanted.length]}';
}

// Offsets add up in another order, so they differ in the last digits.
bool _close(double a, double b) => (a - b).abs() < 0.05;

bool _near(Rect a, Rect b) =>
    _close(a.left, b.left) &&
    _close(a.top, b.top) &&
    _close(a.right, b.right) &&
    _close(a.bottom, b.bottom);

List<_Drawn> _drawn(RenderBox root) {
  final entries = <_Drawn>[];
  void visit(RenderObject object) {
    if (object is RenderParagraph) {
      _paragraph(object, root, entries);
    } else if (object is RenderBox && !_structure(object)) {
      final origin = object.localToGlobal(Offset.zero, ancestor: root);
      entries.add((
        what:
            'box ${object.runtimeType} '
            '${object is RenderDecoratedBox ? object.decoration : ''}',
        where: <Rect>[origin & object.size],
      ));
    }
    object.visitChildren(visit);
  }

  root.visitChildren(visit);
  // Paragraphs come in a different order when there are several.
  return entries..sort((a, b) {
    final byWhat = a.what.compareTo(b.what);
    if (byWhat != 0 || a.where.isEmpty || b.where.isEmpty) return byWhat;
    final (one, other) = (a.where.first, b.where.first);
    for (final (mine, its) in <(double, double)>[
      (one.top, other.top),
      (one.left, other.left),
      (one.right, other.right),
      (one.bottom, other.bottom),
    ]) {
      if (!_close(mine, its)) return mine.compareTo(its);
    }
    return 0;
  });
}

/// Boxes that only hold the document together and paint nothing.
bool _structure(RenderBox box) =>
    box is RenderRepaintBoundary ||
    box is RenderClipRRect ||
    box is RenderSemanticsAnnotations ||
    '${box.runtimeType}' == '_RenderMarkdownPartStack' ||
    box.size.isEmpty;

void _paragraph(RenderParagraph paragraph, RenderBox root, List<_Drawn> out) {
  final origin = paragraph.localToGlobal(Offset.zero, ancestor: root);
  var offset = 0;
  void span(InlineSpan current, TextStyle? inherited) {
    if (current is! TextSpan) {
      offset += 1;
      return;
    }
    final style = inherited?.merge(current.style) ?? current.style;
    final text = current.text ?? '';
    for (final run in RegExp(r'[^\n]+').allMatches(text)) {
      final boxes = paragraph.getBoxesForSelection(
        TextSelection(
          baseOffset: offset + run.start,
          extentOffset: offset + run.end,
        ),
      );
      out.add((
        what:
            'text "${run[0]}" ${boxes.map((box) => box.direction.name)} '
            '${style?.color} ${style?.fontSize} ${style?.fontWeight} '
            '${style?.fontStyle} ${style?.fontFamily} ${style?.decoration} '
            '${style?.height}',
        where: <Rect>[for (final box in boxes) box.toRect().shift(origin)],
      ));
    }
    offset += text.length;
    for (final child in current.children ?? const <InlineSpan>[]) {
      span(child, style);
    }
  }

  span(paragraph.text, null);
}
