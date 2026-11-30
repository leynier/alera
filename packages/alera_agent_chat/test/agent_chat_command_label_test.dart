import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

void main() {
  group('shell wrappers', () {
    for (final (input, expected) in <(String, String)>[
      ("bash -lc 'git status'", 'git status'),
      ('/bin/zsh -lc "npm test"', 'npm test'),
      ('bash -euo pipefail -c "printf ok"', 'printf ok'),
      ('bash -lc -- "printf ok"', 'printf ok'),
      ('bash --login -c "make"', 'make'),
      ("fish -lc 'ls'", 'ls'),
      ("bash -c \$'echo \\'hi\\'; ls'", "echo 'hi'; ls"),
      (r'bash -lc $"npm test"', 'npm test'),
      ('bash \\\n-lc "git status"', 'git status'),
      ('cmd.exe /c "npm test"', 'npm test'),
      ('Bash.exe -lc "git status"', 'git status'),
      (
        r'"C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo -NoProfile '
            r'''-Command 'rg -n -F "new Date()" .' ''',
        'rg -n -F "new Date()" .',
      ),
      (
        r'powershell.exe -NoProf -NonI -ep Bypass -wd C:\repo -Comm "git status"',
        'git status',
      ),
      ('powershell -v 5.1 -c "git status"', 'git status'),
      ("sh -c 'sh -c \"cargo build\"'", 'cargo build'),
      (
        '/bin/zsh -lc \'curl -H "Authorization: Bearer [REDACTED]" '
            'https://example.com\'',
        'curl -H "Authorization: Bearer [REDACTED]" https://example.com',
      ),
    ]) {
      test('$input reads $expected', () {
        expect(agentChatCommandLabel(input), expected);
      });
    }

    for (final input in <String>[
      'fish -c -- "printf ok"',
      'bash -c -- "printf ok" arg0',
      'pwsh -v ignored -c "git status"',
      'bash -lc "git status" 2>&1',
      'bash script.sh',
      // Redaction removed an escaping backslash, so the script's end is lost.
      '/bin/zsh -lc "python3 -c \'token=[REDACTED]"apiToken\\"]; print()\'"',
    ]) {
      test('$input stays as written', () {
        expect(agentChatCommandLabel(input), input);
      });
    }
  });

  group('setup and prefixes', () {
    for (final (input, expected) in <(String, String)>[
      ("bash -lc 'cd /repo && npm test'", 'npm test'),
      ('set -euo pipefail; cargo test', 'cargo test'),
      (': && make', 'make'),
      ('true; make', 'make'),
      ('export CI=1 FOO=bar && pnpm lint', 'pnpm lint'),
      ('FOO=1; make', 'make'),
      ('# check the tree\ngit status', 'git status'),
      ('cd app\nset -e\nflutter test', 'flutter test'),
      ('FOO=1 BAR=2 npm test', 'npm test'),
      ('env -u HOME FOO=1 node a.js', 'node a.js'),
      ('timeout 60 npm test', 'npm test'),
      ('timeout -k 5 30s bash -lc "make check"', 'make check'),
      ('source .venv/bin/activate && pytest -q', 'pytest -q'),
      ("bash -lc 'cd x && rg \"a;b\" | head'", 'rg "a;b" | head'),
      ("bash -lc 'cd x && echo \$(date; whoami)'", r'echo $(date; whoami)'),
    ]) {
      test('$input reads $expected', () {
        expect(agentChatCommandLabel(input), expected);
      });
    }

    for (final input in <String>[
      'cd app',
      'FOO=1',
      'timeout npm test',
      'git status || cd x',
      'sudo apt install jq',
    ]) {
      test('$input stays as written', () {
        expect(agentChatCommandLabel(input), input);
      });
    }

    test('a heredoc body cannot spoil the leading words', () {
      expect(
        agentChatCommandLabel("cd x && cat <<'EOF' > a.txt\nit's\nEOF"),
        "cat <<'EOF' > a.txt\nit's\nEOF",
      );
    });

    test('deep nesting stops', () {
      var command = 'git status';
      for (var depth = 0; depth < 12; depth += 1) {
        command = "sh -c '${command.replaceAll("'", "'\\''")}'";
      }
      expect(agentChatCommandLabel(command), isNot('git status'));
    });
  });
}
