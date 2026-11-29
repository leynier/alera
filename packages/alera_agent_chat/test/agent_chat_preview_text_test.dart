import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:characters/characters.dart';
import 'package:test/test.dart';

void main() {
  test('strips image and link markup down to the labels', () {
    for (final (markdown, plain) in <(String, String)>[
      ('![screenshot](screenshots/shot.png) Verified', 'screenshot Verified'),
      ('[docs](https://en.wikipedia.org/wiki/T3_(protocol))', 'docs'),
      ('[report](outputs/report%20(final).md)', 'report'),
      (r'[report](outputs/report\(final.md)', 'report'),
      ('Ran `pnpm test` and [the API](api.md)', 'Ran pnpm test and the API'),
    ]) {
      expect(agentChatPreviewLine(markdown), plain);
    }
  });

  test('takes the first non-empty line without its bullet', () {
    expect(
      agentChatPreviewLine('\n\n  - Fix   the\tlogin crash\nmore'),
      'Fix the login crash',
    );
    expect(agentChatPreviewLine('   \n  '), isNull);
    expect(agentChatPreviewLine(null), isNull);
  });

  test('never splits an emoji, a flag or an accent when cutting', () {
    const family = '\u{1F468}\u200D\u{1F469}\u200D\u{1F467}';
    const flag = '\u{1F1EA}\u{1F1F8}';
    const accented = 'e\u0301';
    expect(agentChatClampCharacters('ab$family', 3), 'ab$family');
    expect(agentChatClampCharacters('ab${family}cd', 4), 'ab$family…');
    expect(agentChatClampCharacters('a$flag${flag}b', 3), 'a$flag…');
    expect(agentChatClampCharacters('$accented' * 5, 3), '$accented$accented…');
    expect(agentChatClampCharacters('short', 10), 'short');
    expect(agentChatClampCharacters('anything', 0), '');
  });

  test('a task without a title reads its brief as plain text', () {
    final task = AgentChatTask.fromJson(<String, Object?>{
      'taskId': 'task-1',
      'kind': 'delegate',
      'status': 'running',
      'brief': '![diagram](d.png) Review ${'\u{1F600}' * 200}',
    });
    final title = task.displayTitle;
    expect(title.startsWith('diagram Review'), isTrue);
    expect(title.characters.length, 120);
    expect(title.endsWith('…'), isTrue);
  });

  test('a reasoning snippet keeps link labels and whole emoji', () {
    expect(
      agentChatReasoningSnippet('Checking [the docs](docs/a.md). Then more.'),
      'Checking the docs.',
    );
    final long = agentChatReasoningSnippet('\u{1F600}' * 200, maxLength: 10)!;
    expect(long, '${'\u{1F600}' * 9}…');
  });

  test('minute durations always show their seconds', () {
    expect(agentChatDurationLabel(const Duration(seconds: 59)), '59s');
    expect(agentChatDurationLabel(const Duration(minutes: 1)), '1m 0s');
    expect(agentChatDurationLabel(const Duration(minutes: 12)), '12m 0s');
    expect(
      agentChatDurationLabel(const Duration(minutes: 12, seconds: 16)),
      '12m 16s',
    );
    expect(agentChatDurationLabel(const Duration(hours: 1)), '1h');
    expect(
      agentChatDurationLabel(const Duration(hours: 1, minutes: 1)),
      '1h 1m',
    );
  });

  test('quoting selected text appends a blockquote to the draft', () {
    expect(
      agentChatQuoteIntoDraft('', 'Use the cache.'),
      '> Use the cache.\n\n',
    );
    expect(
      agentChatQuoteIntoDraft('Why?  \n', 'Line one\r\n\nLine two  '),
      'Why?\n\n> Line one\n>\n> Line two\n\n',
    );
    expect(agentChatQuoteIntoDraft('keep', '   \n  '), 'keep');
  });
}
