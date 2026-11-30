/// The command a work row names: providers often run a command through a
/// shell (`bash -lc '…'`, `pwsh -NoProfile -Command "…"`) or behind setup
/// (`cd repo &&`, `set -euo pipefail;`, `FOO=1 timeout 60`), which buries
/// what actually ran. [agentChatCommandLabel] peels those layers off.
library;

const Set<String> _shells = <String>{
  'sh',
  'bash',
  'zsh',
  'dash',
  'ash',
  'ksh',
  'fish',
};
const Set<String> _windowsShells = <String>{'cmd', 'powershell', 'pwsh'};
const Set<String> _shellOptionsWithValue = <String>{
  '-o',
  '-O',
  '--rcfile',
  '--init-file',
};

// `-euo pipefail` and `+o history`: a bundle ending in o or O takes a value.
final RegExp _shellBundleWithValue = RegExp(r'^[-+][a-zA-Z]*[oO]$');
final RegExp _shellCommandOption = RegExp(r'^-[a-zA-Z]*c[a-zA-Z]*$');
final RegExp _assignment = RegExp(r'^[A-Za-z_][A-Za-z0-9_]*=');
final RegExp _timeoutOption = RegExp(
  r'^(?:-(?:[fpv]+|[fpv]*[ks].+)|--(?:foreground|preserve-status|verbose)|'
  r'--(?:kill-after|signal)=.+)$',
);
final RegExp _duration = RegExp(r'^\d+(?:\.\d+)?[smhd]?$');

// powershell.exe and pwsh accept any prefix of a parameter at least as long
// as its shortest form, plus a few aliases: (name, shortest, aliases).
const List<(String, String, List<String>)> _powerShellParameters =
    <(String, String, List<String>)>[
      ('command', 'c', <String>[]),
      ('configurationname', 'config', <String>[]),
      ('encodedcommand', 'e', <String>['ec']),
      ('executionpolicy', 'ex', <String>['ep']),
      ('file', 'f', <String>[]),
      ('inputformat', 'inp', <String>['if']),
      ('mta', 'mta', <String>[]),
      ('nologo', 'nol', <String>[]),
      ('noninteractive', 'noni', <String>[]),
      ('noprofile', 'nop', <String>[]),
      ('outputformat', 'o', <String>['of']),
      ('sta', 'sta', <String>[]),
      ('version', 'v', <String>[]),
      ('windowstyle', 'w', <String>[]),
      ('workingdirectory', 'wo', <String>['wd']),
    ];
const Set<String> _powerShellFlags = <String>{
  'mta',
  'nologo',
  'noninteractive',
  'noprofile',
  'sta',
};
const Set<String> _powerShellOptionsWithValue = <String>{
  'configurationname',
  'executionpolicy',
  'inputformat',
  'outputformat',
  'version',
  'windowstyle',
  'workingdirectory',
};

const Set<String> _setupPrograms = <String>{
  'cd',
  'pushd',
  'popd',
  'set',
  ':',
  'true',
  'source',
  '.',
  'set-location',
  'push-location',
  'pop-location',
};
const Set<String> _precommands = <String>{
  'command',
  'builtin',
  'exec',
  'nocorrect',
  'noglob',
  'time',
};

const int _maxPasses = 8;

/// [command] without the shell wrappers, setup segments and prefixes around
/// the command that did the work: `bash -lc 'cd app && FOO=1 npm test'`
/// reads `npm test`. A wrapper whose script takes positional arguments, or
/// whose quoting does not balance, stays as written.
String agentChatCommandLabel(String command) {
  var text = command.trim();
  for (var pass = 0; pass < _maxPasses; pass += 1) {
    final next =
        _withoutShellWrapper(text) ??
        _withoutSetupSegment(text) ??
        _withoutPrefixes(text);
    if (next == null || next.isEmpty || next == text) break;
    text = next;
  }
  return text;
}

/// The script of a `bash -lc '…'`, `cmd /c "…"` or `pwsh -Command "…"`.
String? _withoutShellWrapper(String text) {
  final tokens = _lex(text);
  if (tokens == null || tokens.isEmpty) return null;
  if (tokens.any((token) => token.operator != null)) return null;
  final program = _programName(text.substring(tokens[0].start, tokens[0].end));
  final words = <String>[for (final token in tokens) token.text];
  final index = _shells.contains(program)
      ? _shellScriptIndex(program, words)
      : _windowsShells.contains(program)
      ? _windowsScriptIndex(program, words)
      : null;
  // Arguments after the script reach it as $0, $1…; keep those intact.
  if (index == null || index != words.length - 1) return null;
  final script = words[index].trim();
  return script.isEmpty ? null : script;
}

int? _shellScriptIndex(String shell, List<String> words) {
  for (var index = 1; index < words.length; index += 1) {
    final option = words[index];
    if (option == '--' || !(option.startsWith('-') || option.startsWith('+'))) {
      return null;
    }
    if (_shellOptionsWithValue.contains(option) ||
        _shellBundleWithValue.hasMatch(option)) {
      index += 1;
      continue;
    }
    if (option == '--command' || _shellCommandOption.hasMatch(option)) {
      // fish takes the next word as the script even when it is `--`.
      final skip = shell != 'fish' && index + 1 < words.length;
      return index + (skip && words[index + 1] == '--' ? 2 : 1);
    }
  }
  return null;
}

int? _windowsScriptIndex(String shell, List<String> words) {
  for (var index = 1; index < words.length; index += 1) {
    final option = words[index].toLowerCase();
    if (shell == 'cmd') {
      if (option == '/c') return index + 1;
      if (!option.startsWith('/')) return null;
      continue;
    }
    final parameter = _powerShellParameter(option);
    if (parameter == 'command') return index + 1;
    // pwsh prints its version at -Version; Windows PowerShell reads a value.
    if (parameter == 'version' && shell == 'pwsh') return null;
    if (parameter != null && _powerShellOptionsWithValue.contains(parameter)) {
      index += 1;
      continue;
    }
    if (parameter == null || !_powerShellFlags.contains(parameter)) {
      return null;
    }
  }
  return null;
}

String? _powerShellParameter(String option) {
  if (!option.startsWith('-')) return null;
  final key = option.substring(1);
  for (final (name, shortest, aliases) in _powerShellParameters) {
    if (aliases.contains(key)) return name;
    if (key.length >= shortest.length && name.startsWith(key)) return name;
  }
  return null;
}

/// `cd app && npm test` reads `npm test`: a leading segment that only sets
/// up the shell, a comment or a blank line gives way to what follows it.
String? _withoutSetupSegment(String text) {
  final tokens = _lex(text, untilOperator: true);
  if (tokens == null || tokens.isEmpty) return null;
  final operator = tokens.last.operator;
  if (operator != '&&' && operator != ';' && operator != '\n') return null;
  final words = <String>[
    for (final token in tokens.take(tokens.length - 1)) token.text,
  ];
  if (!_isSetup(words)) return null;
  final rest = text.substring(tokens.last.end).trim();
  return rest.isEmpty ? null : rest;
}

bool _isSetup(List<String> words) {
  if (words.isEmpty) return true;
  if (words.every(_assignment.hasMatch)) return true;
  final program = words.first.toLowerCase();
  if (program == 'export') return words.skip(1).every(_isExportArgument);
  return _setupPrograms.contains(program);
}

bool _isExportArgument(String word) =>
    word.startsWith('-') || _assignment.hasMatch(word);

/// `FOO=1 timeout 60 npm test` reads `npm test`.
String? _withoutPrefixes(String text) {
  final tokens = _lex(text, untilOperator: true);
  if (tokens == null) return null;
  final words = [
    for (final token in tokens)
      if (token.operator == null) token,
  ];
  var index = 0;
  while (index < words.length) {
    final word = words[index].text;
    if (_assignment.hasMatch(word) || _precommands.contains(word)) {
      index += 1;
    } else if (word == 'env') {
      index += 1;
      while (index < words.length) {
        final option = words[index].text;
        if (option == '-u' || option == '--unset' || option == '-C') {
          index += 2;
        } else if (option.startsWith('-') || _assignment.hasMatch(option)) {
          index += 1;
        } else {
          break;
        }
      }
    } else if (word == 'timeout') {
      index += 1;
      while (index < words.length) {
        final option = words[index].text;
        if (option == '-s' || option == '-k') {
          index += 2;
        } else if (_timeoutOption.hasMatch(option)) {
          index += 1;
        } else {
          break;
        }
      }
      if (index >= words.length || !_duration.hasMatch(words[index].text)) {
        return null;
      }
      index += 1;
    } else {
      break;
    }
  }
  if (index == 0 || index >= words.length) return null;
  return text.substring(words[index].start).trim();
}

/// The lowercase name of the program at [raw], without quotes, directories
/// or `.exe`.
String _programName(String raw) {
  final unquoted = raw.replaceAll(RegExp('["\']'), '');
  final name = unquoted.split(RegExp(r'[\\/]')).last.toLowerCase();
  return name.endsWith('.exe') ? name.substring(0, name.length - 4) : name;
}

/// A word with its quoting resolved, or a control operator, with where it
/// sits in the input.
final class _Token {
  const _Token.word(this.text, this.start, this.end) : operator = null;
  const _Token.operator(String this.operator, this.start, this.end) : text = '';

  final String text;
  final String? operator;
  final int start;
  final int end;
}

const Set<String> _twoCharOperators = <String>{
  '&&',
  '||',
  ';;',
  '|&',
  '<<',
  '>>',
  '>&',
  '<&',
  '&>',
};
const Map<String, String> _ansiCEscapes = <String, String>{
  'a': '\u0007',
  'b': '\b',
  'e': '\u001b',
  'E': '\u001b',
  'f': '\f',
  'n': '\n',
  'r': '\r',
  't': '\t',
  'v': '\v',
  r'\': r'\',
  "'": "'",
  '"': '"',
  '?': '?',
};

/// Splits [input] the way a POSIX shell does, enough to find words and
/// control operators. Null when its quoting does not balance. With
/// [untilOperator] it stops after the first operator, so a heredoc body
/// later on cannot spoil the leading words.
List<_Token>? _lex(String input, {bool untilOperator = false}) {
  final tokens = <_Token>[];
  final buffer = StringBuffer();
  String? quote;
  var wordStart = -1;
  var substitution = 0;
  var backticks = false;

  void endWord(int end) {
    if (wordStart < 0) return;
    tokens.add(_Token.word(buffer.toString(), wordStart, end));
    buffer.clear();
    wordStart = -1;
  }

  void startWord(int index) {
    if (wordStart < 0) wordStart = index;
  }

  for (var index = 0; index < input.length; index += 1) {
    final char = input[index];
    final next = index + 1 < input.length ? input[index + 1] : '';
    // Inside `$(…)` or backticks the text stays as written; quotes there
    // only keep their operators from counting.
    if (quote != null && (substitution > 0 || backticks)) {
      buffer.write(char);
      if (char == r'\' && next.isNotEmpty && quote != "'") {
        buffer.write(next);
        index += 1;
      } else if (char == quote[quote.length - 1]) {
        quote = null;
      }
      continue;
    }
    if (quote == "'") {
      if (char == "'") {
        quote = null;
      } else {
        buffer.write(char);
      }
      continue;
    }
    if (quote == r"$'") {
      if (char == "'") {
        quote = null;
      } else if (char == r'\' && next.isNotEmpty) {
        buffer.write(_ansiCEscapes[next] ?? '\\$next');
        index += 1;
      } else {
        buffer.write(char);
      }
      continue;
    }
    if (quote == '"') {
      if (char == r'\' && r'$`"\'.contains(next) && next.isNotEmpty) {
        buffer.write(next);
        index += 1;
      } else if (char == r'\' && next == '\n') {
        index += 1;
      } else if (char == '"') {
        quote = null;
      } else {
        buffer.write(char);
      }
      continue;
    }
    if (substitution > 0 || backticks) {
      buffer.write(char);
      if (char == "'" || char == '"') {
        quote = char;
      } else if (char == '`') {
        backticks = !backticks;
      } else if (char == '(' && !backticks) {
        substitution += 1;
      } else if (char == ')' && !backticks) {
        substitution -= 1;
      }
      continue;
    }
    if (char == r'\') {
      if (next == '\n') {
        index += 1;
        continue;
      }
      startWord(index);
      if (next.isNotEmpty) buffer.write(next);
      index += 1;
      continue;
    }
    if (char == ' ' || char == '\t' || char == '\r') {
      endWord(index);
      continue;
    }
    if (char == '#' && wordStart < 0) {
      while (index + 1 < input.length && input[index + 1] != '\n') {
        index += 1;
      }
      continue;
    }
    if (char == "'" || char == '"') {
      startWord(index);
      quote = char;
      continue;
    }
    if (char == r'$' && (next == "'" || next == '"')) {
      startWord(index);
      quote = next == "'" ? r"$'" : '"';
      index += 1;
      continue;
    }
    if (char == r'$' && next == '(') {
      startWord(index);
      buffer.write(r'$(');
      substitution = 1;
      index += 1;
      continue;
    }
    if (char == '`') {
      startWord(index);
      buffer.write(char);
      backticks = true;
      continue;
    }
    if ('\n;&|<>()'.contains(char)) {
      endWord(index);
      final pair = '$char$next';
      final operator = _twoCharOperators.contains(pair) ? pair : char;
      tokens.add(_Token.operator(operator, index, index + operator.length));
      index += operator.length - 1;
      if (untilOperator) return tokens;
      continue;
    }
    startWord(index);
    buffer.write(char);
  }
  if (quote != null || substitution > 0 || backticks) return null;
  endWord(input.length);
  return tokens;
}
