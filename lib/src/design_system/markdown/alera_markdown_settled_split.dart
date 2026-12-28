import 'package:flutter/foundation.dart';
import 'package:gpt_markdown/gpt_markdown.dart';

/// The fewest characters in a settled part: a short answer stays in one part,
/// as it always was, and a long one has few.
const int aleraMarkdownSettledPartLength = 2048;

/// Tests lower it to cut at every chance the rule gives.
@visibleForTesting
int debugAleraMarkdownPartLength = aleraMarkdownSettledPartLength;

// The parser's own block pass, joined the same way it joins it, so a blank
// line is a separator here only when it is one there.
final RegExp _blocks = RegExp(
  MarkdownComponent.globalComponents
      .map((component) => component.exp.pattern)
      .join('|'),
  multiLine: true,
  dotAll: true,
);

// Where display math opens, with the spaces the parser takes with it.
final RegExp _mathOpening = RegExp(r' *\\\[');

/// [markdown] as the parser reads it: `\n` line ends and no outer whitespace.
String aleraMarkdownNormalized(String markdown) =>
    (markdown.contains('\r')
            ? markdown.replaceAll('\r\n', '\n').replaceAll('\r', '\n')
            : markdown)
        .trim();

/// The offsets in [text], after [start], where a streaming document can be
/// cut into parts that parse on their own, whatever text arrives later.
///
/// [text] is [aleraMarkdownNormalized] and [start] is 0 or an earlier cut.
/// A cut sits right after a run of blank lines, and only when:
///
/// * the parser reads that run as a separator between blocks. Blank lines
///   inside a code fence, an open one included, or inside display math belong
///   to that block, so the block is never cut;
/// * no display math is left open before it. An unmatched `\[` turns
///   everything up to a later `\]` into math, so nothing after it is settled.
///
/// Every other construct of the parser ends at a blank line, so what follows
/// cannot change it. The text after the last cut is never settled.
List<int> aleraMarkdownSettledCuts(String text, {int start = 0}) {
  final minLength = debugAleraMarkdownPartLength;
  final cuts = <int>[];
  // Cheap way out for a short tail or one block without blank lines.
  if (text.length - start <= minLength ||
      !text.contains('\n\n', start + minLength - 2)) {
    return cuts;
  }
  var partStart = start;
  var plainStart = start;
  for (final block in _blocks.allMatches(text, start)) {
    // An indented line that opens display math is a block of its own until the
    // math closes.
    if (text.substring(plainStart, block.start).contains(r'\[') ||
        (_mathOpening.matchAsPrefix(text, block.start) != null &&
            !block[0]!.contains(r'\]'))) {
      break;
    }
    plainStart = block.end;
    if (text.startsWith('\n\n', block.start) &&
        block.end - partStart >= minLength) {
      cuts.add(block.end);
      partStart = block.end;
    }
  }
  return cuts;
}
