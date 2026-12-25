/// Masks secrets before a log line reaches disk or a crash report.
///
/// Redaction lives in the sink rather than at the call sites because a
/// diagnostics bundle is meant to be shared, and a call site that forgets to
/// mask looks exactly like one that had nothing to mask.
library;

const String kRedactedPlaceholder = '[redacted]';

/// Caps a single dynamic value before regex redaction and JSON serialization.
///
/// A record can contain a user-provided exception or stack trace. Keeping the
/// cap in this shared redaction boundary also bounds the console path, which
/// formats records independently of the file sink. Oversized fields are
/// omitted as a whole so a secret is never exposed by truncating around it.
const int _kMaxLogTextLength = 8 * 1024;
const String _kOversizedLogTextPlaceholder = '[oversized log field omitted]';

/// Values shorter than this are not distinctive enough to register: they would
/// collide with ordinary words and mask unrelated text.
const int kMinRegisteredSecretLength = 8;

final RegExp _keyedSecretPattern = RegExp(
  r'\b(token|secret|password|passwd|api[_-]?key|authorization|deviceToken)\b"?\s*[:=]\s*"?([^\s",;}\)]+)',
  caseSensitive: false,
);

/// A bare `Authorization` value: the scheme and its credential.
final RegExp _authorizationWordsPattern = RegExp(
  r'\b(authorization)\b\\?"?\s*[:=]\s*\\?"?[^\s",;}\)\\]+(?:[ \t]+[^\s",;}\)\\]+)?',
  caseSensitive: false,
);

/// Every form of an `Authorization` value: quoted, a list, the schemes that add
/// `name=value` parts after commas, and two bare words that may have a
/// backslash. Other text after a comma stays.
final RegExp _authorizationPattern = () {
  // No value runs into the next header, which is then masked by itself.
  const go = r"""(?!\bauthorization\b\\?["']?\s*[:=])""";
  const inDouble = '"(?:$go(?:\\\\$go.|[^"\\\\\\r\\n]))*';
  const inSingle = "'(?:$go(?:\\\\$go.|[^'\\\\\\r\\n]))*";
  // A JSON string inside another: `\"` closes it, `\\\"` is a quote in it.
  const inEscaped =
      r'\\"(?:'
      '$go'
      r'(?:\\\\\\"|\\[^"\r\n]|[^"\\\r\n]))*';
  const word = '(?:$go(?:[^\\s",})\\\\]|\\\\(?!")))+';
  const inList = '\\[(?:$go[^\\]\\r\\n])*\\]?';
  const part =
      '[\\w-]+=(?:$inEscaped(?:\\\\")?|$inDouble"?|$inSingle\'?|$word)';
  // A header may go on in the next line, which then starts with a space.
  const gap = r'(?:[ \t]|\r?\n[ \t])';
  const withParts =
      '(?:digest|oauth|hawk|mac|signature|vapid|hoba|mutual|gnap|dpop|'
      'concealed|privatetoken|\\w+-[\\w-]+)$gap+$part(?:[ \\t]*,$gap*$part)*';
  return RegExp(
    r"""\b(authorization)\b\\?["']?\s*[:=]\s*"""
    '(?:$inEscaped|$inDouble|$inSingle|$inList|$withParts|'
    '$word(?:[ \\t]+$word)?)',
    caseSensitive: false,
  );
}();

final RegExp _bearerPattern = RegExp(
  r'\b(?:bearer\s+)+([A-Za-z0-9._\-+/=]+)',
  caseSensitive: false,
);

final Set<String> _registeredSecrets = <String>{};

/// Registers a literal value that must never appear in output.
///
/// The app knows its own runtime host token, so masking the exact value catches
/// it even when it is logged without a recognizable key beside it.
void registerLogSecret(String value) {
  final trimmed = value.trim();
  if (trimmed.length < kMinRegisteredSecretLength) {
    return;
  }
  _registeredSecrets.add(trimmed);
}

/// Drops every registered literal. Exposed for tests, which must not leak
/// registrations into each other.
void resetRegisteredLogSecrets() => _registeredSecrets.clear();

/// Every rule reads the same text and what they find is joined, so no rule can
/// hide from another the name that tells it where a secret is.
String _maskSecrets(String text) {
  final found = <(int, int, String)>[
    for (final pattern in [
      _authorizationPattern,
      _authorizationWordsPattern,
      _keyedSecretPattern,
    ])
      for (final match in pattern.allMatches(text))
        (match.start, match.end, '${match.group(1)}='),
    for (final match in _bearerPattern.allMatches(text))
      (match.start, match.end, 'Bearer '),
  ]..sort((a, b) => a.$1.compareTo(b.$1));
  final output = StringBuffer();
  var end = 0;
  for (final (start, stop, label) in found) {
    if (start >= end) {
      output.write('${text.substring(end, start)}$label$kRedactedPlaceholder');
    }
    if (stop > end) end = stop;
  }
  output.write(text.substring(end));
  return output.toString();
}

/// Replaces every known secret in [input] with [kRedactedPlaceholder].
String redactLogText(String input) {
  if (input.length > _kMaxLogTextLength) {
    return _kOversizedLogTextPlaceholder;
  }
  var output = input;
  for (final secret in _registeredSecrets) {
    if (output.contains(secret)) {
      output = output.replaceAll(secret, kRedactedPlaceholder);
    }
  }
  return _maskSecrets(output);
}
