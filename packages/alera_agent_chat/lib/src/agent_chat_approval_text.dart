import 'dart:math' as math;

/// One piece of approval text. [named] is set when [text] is the visible
/// name of characters a screen would not draw (`\r`, `U+202E`), so a card
/// can tint it apart from the text the agent wrote.
class const AgentChatApprovalTextPart(
  final String text, {
  final bool named = false,
}) {
  @override
  bool operator ==(Object other) =>
      other is AgentChatApprovalTextPart &&
      other.text == text &&
      other.named == named;

  @override
  int get hashCode => Object.hash(text, named);

  @override
  String toString() => named ? '<$text>' : text;
}

/// How much approval text a card lays out. Lengths are UTF-16 units.
class const AgentChatApprovalTextLimit({
  /// The beginning and the end shown together, at most.
  final int length = 100000,

  /// Runs of named characters shown at most in the beginning.
  final int namedRuns = 2000,

  /// The end shown at most when the text is cut.
  final int tailLength = 4000,

  /// Runs of named characters shown at most in the end.
  final int tailNamedRuns = 200,
});

/// Approval text split for display; see [agentChatApprovalTextParts].
class const AgentChatApprovalText({
  /// The text, or its shown beginning when it is cut.
  required final List<AgentChatApprovalTextPart> parts,

  /// The shown end of a cut text; empty when the text is whole.
  required final List<AgentChatApprovalTextPart> tail,

  /// UTF-16 units of the text that [parts] covers.
  required final int shownLength,

  /// UTF-16 units between the beginning and the end that are not shown;
  /// 0 when the text is whole.
  required final int hiddenLength,

  /// UTF-16 units of the whole text.
  required final int length,
}) {
  /// Whether any character was replaced by its name.
  bool get hasNamed =>
      parts.any((part) => part.named) || tail.any((part) => part.named);
}

// Control, format, separator and default-ignorable characters draw as
// nothing or as a blank box, and some reorder the text beside them (bidi
// overrides). A line feed and a tab draw as themselves and stay.
final RegExp _undrawn = RegExp(
  r'[\x00-\x08\x0B-\x1F\x7F-\x9F\u2028\u2029\p{Cf}'
  r'\p{Default_Ignorable_Code_Point}]',
  unicode: true,
);
final RegExp _pictograph = RegExp(
  r'^\p{Extended_Pictographic}$',
  unicode: true,
);
// The pictographic range also holds code points reserved for future emoji.
final RegExp _emoji = RegExp(r'^\p{Emoji}$', unicode: true);
final RegExp _skinToneBase = RegExp(
  r'^\p{Emoji_Modifier_Base}$',
  unicode: true,
);

const Map<int, String> _names = <int, String>{
  0x0D: r'\r',
  0x08: r'\b',
  0x1B: r'\e',
};
const int _joiner = 0x200D;
const int _textSelector = 0xFE0E;
const int _emojiSelector = 0xFE0F;
const int _keycap = 0x20E3;

bool _isSkinTone(int codePoint) => codePoint >= 0x1F3FB && codePoint <= 0x1F3FF;

// An emoji that is not a skin tone, which only colours the emoji before it.
bool _isPicture(int codePoint) {
  if (codePoint < 0 || _isSkinTone(codePoint)) return false;
  final character = String.fromCharCode(codePoint);
  return _pictograph.hasMatch(character) && _emoji.hasMatch(character);
}

// A digit, # or *.
bool _isKeycapBase(int codePoint) =>
    (codePoint >= 0x30 && codePoint <= 0x39) ||
    codePoint == 0x23 ||
    codePoint == 0x2A;

bool _isHigh(int unit) => unit >= 0xD800 && unit <= 0xDBFF;
bool _isLow(int unit) => unit >= 0xDC00 && unit <= 0xDFFF;

/// The code point that ends at [end], or -1 at the start of the text.
int _codePointBefore(String text, int end) {
  if (end <= 0) return -1;
  final unit = text.codeUnitAt(end - 1);
  if (_isLow(unit) && end >= 2) {
    final lead = text.codeUnitAt(end - 2);
    if (_isHigh(lead)) return 0x10000 + ((lead - 0xD800) << 10) + unit - 0xDC00;
  }
  return unit;
}

/// The code point that starts at [index], or -1 past the end.
int _codePointAt(String text, int index) {
  if (index >= text.length) return -1;
  final unit = text.codeUnitAt(index);
  if (_isHigh(unit) && index + 1 < text.length) {
    final trail = text.codeUnitAt(index + 1);
    if (_isLow(trail))
      return 0x10000 + ((unit - 0xD800) << 10) + trail - 0xDC00;
  }
  return unit;
}

/// Whether the undrawn character at [index] belongs to an emoji: a joiner
/// directly between two emoji, or a presentation selector directly after an
/// emoji or inside a keycap. Anywhere else it is named.
bool _insideEmoji(String text, int index, int codePoint) {
  if (codePoint != _joiner &&
      codePoint != _emojiSelector &&
      codePoint != _textSelector) {
    return false;
  }
  final before = _codePointBefore(text, index);
  final after = _codePointAt(text, index + 1);
  if (codePoint != _joiner) {
    return _isPicture(before) ||
        (codePoint == _emojiSelector &&
            _isKeycapBase(before) &&
            after == _keycap);
  }
  if (!_isPicture(after)) return false;
  if (_isPicture(before)) return true;
  // The emoji before the joiner may end in its selector or its skin tone.
  final base = _codePointBefore(text, index - (before > 0xFFFF ? 2 : 1));
  if (before == _emojiSelector) return _isPicture(base);
  return _isSkinTone(before) &&
      base >= 0 &&
      _skinToneBase.hasMatch(String.fromCharCode(base));
}

String _name(int codePoint) =>
    _names[codePoint] ??
    'U+${codePoint.toRadixString(16).toUpperCase().padLeft(4, '0')}';

typedef _Scan = ({
  List<AgentChatApprovalTextPart> parts,
  List<int> starts,
  int stop,
});

/// [shown] in parts, each undrawn character replaced by its name, up to
/// [namedRuns] runs of them. `starts[i]` is where part `i` begins in [shown]
/// and `stop` is where the parts end.
_Scan _scan(String shown, int namedRuns) {
  final parts = <AgentChatApprovalTextPart>[];
  final starts = <int>[];
  var stop = shown.length;
  var end = 0;
  final names = StringBuffer();
  var namesStart = 0;
  var runs = 0;
  for (final match in _undrawn.allMatches(shown)) {
    final codePoint = _codePointAt(shown, match.start);
    if (_insideEmoji(shown, match.start, codePoint)) continue;
    if (match.start > end || names.isEmpty) {
      if (runs == namedRuns) {
        stop = match.start;
        break;
      }
      if (names.isNotEmpty) {
        parts.add(AgentChatApprovalTextPart(names.toString(), named: true));
        starts.add(namesStart);
      }
      if (match.start > end) {
        parts.add(AgentChatApprovalTextPart(shown.substring(end, match.start)));
        starts.add(end);
      }
      names.clear();
      namesStart = match.start;
      runs += 1;
    }
    names.write(_name(codePoint));
    end = match.end;
  }
  if (names.isNotEmpty) {
    parts.add(AgentChatApprovalTextPart(names.toString(), named: true));
    starts.add(namesStart);
  }
  if (end < stop) {
    parts.add(AgentChatApprovalTextPart(shown.substring(end, stop)));
    starts.add(end);
  }
  return (parts: parts, starts: starts, stop: stop);
}

bool _splitsCodePoint(String text, int index) =>
    index > 0 &&
    index < text.length &&
    _isLow(text.codeUnitAt(index)) &&
    _isHigh(text.codeUnitAt(index - 1));

/// Approval text (a command, a patch, a tool's input) in parts, with every
/// character a screen would not draw shown by name: control characters,
/// bidi overrides, zero-width and other format characters, and variation
/// selectors outside an emoji. A hidden payload cannot then be approved
/// unseen. Text past [limit] is cut in the middle: [AgentChatApprovalText.
/// parts] is its beginning and [AgentChatApprovalText.tail] its end, so what
/// the text ends with is always shown. No cut falls inside a code point.
AgentChatApprovalText agentChatApprovalTextParts(
  String text, {
  AgentChatApprovalTextLimit limit = const AgentChatApprovalTextLimit(),
}) {
  final length = text.length;
  final tailLength = math.max(0, math.min(limit.tailLength, limit.length));
  var headEnd = length > limit.length
      ? math.max(0, limit.length - tailLength)
      : length;
  if (_splitsCodePoint(text, headEnd)) headEnd -= 1;
  final head = _scan(
    headEnd < length ? text.substring(0, headEnd) : text,
    limit.namedRuns,
  );
  if (head.stop == length) {
    return AgentChatApprovalText(
      parts: List.unmodifiable(head.parts),
      tail: const <AgentChatApprovalTextPart>[],
      shownLength: length,
      hiddenLength: 0,
      length: length,
    );
  }
  var tailStart = math.max(head.stop, length - tailLength);
  if (_splitsCodePoint(text, tailStart)) tailStart += 1;
  final end = _scan(text.substring(tailStart), -1);
  // Past its runs the end keeps the last of them.
  var first = 0;
  var runs = 0;
  for (var index = end.parts.length - 1; index >= 0; index -= 1) {
    if (!end.parts[index].named) continue;
    if (runs == limit.tailNamedRuns) {
      first = index + 1;
      break;
    }
    runs += 1;
  }
  final tail = first == 0 ? end.parts : end.parts.sublist(first);
  tailStart += first < end.starts.length ? end.starts[first] : end.stop;
  // The end begins where the beginning stopped: nothing is hidden.
  if (tailStart == head.stop) {
    return AgentChatApprovalText(
      parts: List.unmodifiable(<AgentChatApprovalTextPart>[
        ...head.parts,
        ...tail,
      ]),
      tail: const <AgentChatApprovalTextPart>[],
      shownLength: length,
      hiddenLength: 0,
      length: length,
    );
  }
  return AgentChatApprovalText(
    parts: List.unmodifiable(head.parts),
    tail: List.unmodifiable(tail),
    shownLength: head.stop,
    hiddenLength: tailStart - head.stop,
    length: length,
  );
}

/// The note between the two ends of cut approval text.
String agentChatApprovalTextHiddenNote(int hidden) => hidden == 1
    ? '… 1 character in the middle is not shown. The text ends with:'
    : '… $hidden characters in the middle are not shown. '
          'The text ends with:';

/// [text] as one string with undrawn characters named and a cut marked by
/// the hidden note, for one-line places such as a path or a directory.
/// Cards that can tint use [agentChatApprovalTextParts].
String agentChatApprovalTextInline(String text) {
  final scan = agentChatApprovalTextParts(text);
  final head = scan.parts.map((part) => part.text).join();
  if (scan.hiddenLength == 0) return head;
  final tail = scan.tail.map((part) => part.text).join();
  return '$head ${agentChatApprovalTextHiddenNote(scan.hiddenLength)} $tail';
}
