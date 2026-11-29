import 'package:characters/characters.dart';

// `![alt](src)` and `[label](target)`, with a target that may hold escaped
// or balanced parentheses (`wiki/T3_(protocol)`).
final RegExp _markdownLink = RegExp(
  r'!?\[([^\]]+)\]\((?:\\.|[^\\()]|\((?:\\.|[^\\()])*\))*\)',
);
final RegExp _listBullet = RegExp(r'^[ \t]*[-*][ \t]+', multiLine: true);
final RegExp _whitespace = RegExp(r'\s+');

/// [text] without Markdown image and link syntax (each keeps its label),
/// code backticks or list bullets, so a card reads as plain prose.
String agentChatStripPreviewMarkup(String text) => text
    .replaceAllMapped(_markdownLink, (match) => match[1]!)
    .replaceAll('`', '')
    .replaceAll(_listBullet, '');

/// [text] cut to at most [maxLength] user-perceived characters, ending in
/// an ellipsis when cut. It counts grapheme clusters, so an emoji, a flag
/// or an accented letter is never split in half.
String agentChatClampCharacters(String text, int maxLength) {
  final characters = text.characters;
  if (maxLength <= 0) return '';
  if (characters.length <= maxLength) return text;
  return '${characters.take(maxLength - 1).toString().trimRight()}…';
}

/// The first non-empty line of [text] as plain prose for a card or a list
/// row: Markdown links and images reduced to their labels, whitespace
/// collapsed, at most [maxLength] characters. Null when nothing is left.
String? agentChatPreviewLine(String? text, {int maxLength = 140}) {
  if (text == null) return null;
  for (final line in agentChatStripPreviewMarkup(text).split('\n')) {
    final flat = line.replaceAll(_whitespace, ' ').trim();
    if (flat.isNotEmpty) return agentChatClampCharacters(flat, maxLength);
  }
  return null;
}

/// [draft] with [selection] appended as a Markdown blockquote, for Quote on
/// selected reply text: every line of the selection starts with `> `, blank
/// lines stay inside the quote as `>`, and a blank line separates the quote
/// from text before it and from what the person types next.
String agentChatQuoteIntoDraft(String draft, String selection) {
  final lines = selection.replaceAll('\r\n', '\n').trim().split('\n');
  if (lines.length == 1 && lines.single.trim().isEmpty) return draft;
  final quote = lines
      .map((line) => line.trim().isEmpty ? '>' : '> ${line.trimRight()}')
      .join('\n');
  final before = draft.trimRight();
  return before.isEmpty ? '$quote\n\n' : '$before\n\n$quote\n\n';
}
