import 'dart:collection';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/painting.dart';
import 'package:re_highlight/languages/all.dart';
import 'package:re_highlight/re_highlight.dart';

// Highlighting runs on the UI isolate, so it is bounded like on desktop:
// only finished code, only up to this size, and each result is cached for
// later rebuilds of the same message.
const int _maxHighlightedCodeLength = 12000;
const int _highlightCacheLimit = 64;

final LinkedHashMap<(String, String), TextSpan?> _cache =
    LinkedHashMap<(String, String), TextSpan?>();

/// The desktop Alera syntax colors, so a fence reads the same on both apps.
const Map<String, TextStyle> aleraCodeSyntaxTheme = <String, TextStyle>{
  'root': TextStyle(color: AleraTokens.foreground),
  'keyword': TextStyle(color: AleraTokens.syntaxKeyword),
  'meta-keyword': TextStyle(color: AleraTokens.syntaxKeyword),
  'template-tag': TextStyle(color: AleraTokens.syntaxKeyword),
  'operator': TextStyle(color: AleraTokens.syntaxOperator),
  'function': TextStyle(color: AleraTokens.syntaxFunction),
  'title': TextStyle(color: AleraTokens.syntaxFunction),
  'title.function_': TextStyle(color: AleraTokens.syntaxFunction),
  'string': TextStyle(color: AleraTokens.success),
  'meta-string': TextStyle(color: AleraTokens.success),
  'comment': TextStyle(color: AleraTokens.foregroundFaint),
  'quote': TextStyle(color: AleraTokens.foregroundFaint),
  'number': TextStyle(color: AleraTokens.warning),
  'literal': TextStyle(color: AleraTokens.syntaxLiteral),
  'built_in': TextStyle(color: AleraTokens.syntaxLiteral),
  'variable': TextStyle(color: AleraTokens.syntaxVariable),
  'type': TextStyle(color: AleraTokens.syntaxOperator),
  'title.class_': TextStyle(color: AleraTokens.syntaxLiteral),
  'class-title': TextStyle(color: AleraTokens.syntaxLiteral),
  'attr': TextStyle(color: AleraTokens.syntaxLiteral),
  'attribute': TextStyle(color: AleraTokens.syntaxLiteral),
  'meta': TextStyle(color: AleraTokens.foregroundMuted),
  'selector-tag': TextStyle(color: AleraTokens.syntaxKeyword),
  'selector-class': TextStyle(color: AleraTokens.syntaxLiteral),
  'selector-attr': TextStyle(color: AleraTokens.syntaxLiteral),
  'selector-pseudo': TextStyle(color: AleraTokens.syntaxOperator),
  'name': TextStyle(color: AleraTokens.syntaxFunction),
  'subst': TextStyle(color: AleraTokens.foreground),
  'addition': TextStyle(color: AleraTokens.success),
  'deletion': TextStyle(color: AleraTokens.error),
};

/// Common fence names that are not the highlighter's language ids.
const Map<String, String> _aliases = <String, String>{
  'sh': 'bash',
  'shell': 'bash',
  'zsh': 'bash',
  'console': 'bash',
  'js': 'javascript',
  'ts': 'typescript',
  'py': 'python',
  'rs': 'rust',
  'yml': 'yaml',
  'kt': 'kotlin',
  'md': 'markdown',
};

/// [code] colored as [language] in the mono style, or null when the
/// language is unknown, the code is too long, or highlighting fails, so the
/// caller shows it plain.
TextSpan? aleraHighlightCode(String code, String language) {
  final trimmed = language.trim().toLowerCase();
  final normalized = _aliases[trimmed] ?? trimmed;
  final mode = builtinAllLanguages[normalized];
  if (mode == null || code.length > _maxHighlightedCodeLength) return null;
  final key = (normalized, code);
  if (_cache.containsKey(key)) {
    final cached = _cache.remove(key);
    _cache[key] = cached;
    return cached;
  }
  TextSpan? span;
  try {
    final highlighter = Highlight()..registerLanguage(normalized, mode);
    final result = highlighter.highlight(code: code, language: normalized);
    final renderer = TextSpanRenderer(
      AleraTokens.monoStyle.copyWith(color: AleraTokens.foreground),
      aleraCodeSyntaxTheme,
    );
    result.render(renderer);
    span = renderer.span;
  } on Object {
    span = null;
  }
  _cache[key] = span;
  while (_cache.length > _highlightCacheLimit) {
    _cache.remove(_cache.keys.first);
  }
  return span;
}
