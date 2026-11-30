/// A run of a sent message's text, and the link it opens when it is one.
typedef AgentChatTextRun = ({String text, String? link});

// `[label](target)` as people paste it, then bare web and chat links.
final RegExp _links = RegExp(
  r'\[([^\]\n]+)\]\(([^)\s]+)\)|\b((?:https?|alera-chat)://[^\s<>"]+)',
  caseSensitive: false,
);

// Prose punctuation right after a bare link belongs to the sentence.
final RegExp _trailing = RegExp(r'''[.,;:!?'"]+$''');

/// [text] split into plain runs and link runs: Markdown links show their
/// label and open their target; bare `http`, `https` and `alera-chat` links
/// open themselves. A bare link drops trailing sentence punctuation and a
/// closing parenthesis it never opened.
List<AgentChatTextRun> agentChatTextLinks(String text) {
  final runs = <AgentChatTextRun>[];
  var cursor = 0;
  for (final match in _links.allMatches(text)) {
    String label;
    String link;
    var end = match.end;
    if (match[3] case final bare?) {
      link = _trimBare(bare);
      label = link;
      end = match.start + link.length;
    } else {
      label = match[1]!;
      link = match[2]!;
    }
    if (match.start > cursor) {
      runs.add((text: text.substring(cursor, match.start), link: null));
    }
    runs.add((text: label, link: link));
    cursor = end;
  }
  if (cursor < text.length) {
    runs.add((text: text.substring(cursor), link: null));
  }
  return runs;
}

String _trimBare(String link) {
  var trimmed = link.replaceFirst(_trailing, '');
  while (trimmed.endsWith(')') &&
      ')'.allMatches(trimmed).length > '('.allMatches(trimmed).length) {
    trimmed = trimmed
        .substring(0, trimmed.length - 1)
        .replaceFirst(_trailing, '');
  }
  return trimmed;
}
