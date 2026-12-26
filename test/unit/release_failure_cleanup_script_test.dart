import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the release workflow cleans up through the script', () {
    final workflow = File('.github/workflows/release-cut.yml')
        .readAsStringSync();

    expect(
      workflow,
      contains('bash tool/release/cleanup_unpublished_releases.sh'),
    );
    expect(workflow, isNot(contains('gh release delete')));
  });

  group('release failure cleanup', () {
    late Directory temp;

    setUp(() {
      temp = Directory.systemTemp.createTempSync('alera-release-cleanup-');
    });

    tearDown(() => temp.deleteSync(recursive: true));

    // Each release answers `gh release view` with the content of its file:
    // `true` is a draft, `false` is public, and no file means no release.
    ({int exitCode, List<String> calls, String output}) cleanup(
      Map<String, String> releases,
    ) {
      final bin = Directory('${temp.path}/bin')..createSync();
      final state = Directory('${temp.path}/releases')..createSync();
      final log = File('${temp.path}/calls.log')..writeAsStringSync('');
      for (final MapEntry(key: tag, value: answer) in releases.entries) {
        if (answer != 'absent') {
          File('${state.path}/$tag').writeAsStringSync(answer);
        }
      }
      File('${bin.path}/gh').writeAsStringSync(r'''#!/usr/bin/env bash
file="$FAKE_RELEASES/$3"
if [[ "$2" == "view" ]]; then
  if [[ ! -e "$file" ]]; then
    echo "release not found" >&2
    exit 1
  fi
  if [[ "$(cat "$file")" == "error" ]]; then
    echo "HTTP 502" >&2
    exit 1
  fi
  cat "$file"
  exit 0
fi
echo "gh $2 $3" >>"$FAKE_LOG"
rm "$file"
''');
      File('${bin.path}/git').writeAsStringSync(
        '#!/usr/bin/env bash\necho "git \$*" >>"\$FAKE_LOG"\n',
      );
      File('${bin.path}/sleep').writeAsStringSync('#!/usr/bin/env bash\n');
      Process.runSync('chmod', <String>[
        '+x',
        for (final name in <String>['gh', 'git', 'sleep']) '${bin.path}/$name',
      ]);
      final result = Process.runSync(
        'bash',
        <String>[
          'tool/release/cleanup_unpublished_releases.sh',
          'owner/repository',
          ...releases.keys,
        ],
        environment: <String, String>{
          'PATH': '${bin.path}:${Platform.environment['PATH'] ?? ''}',
          'FAKE_LOG': log.path,
          'FAKE_RELEASES': state.path,
        },
      );
      return (
        exitCode: result.exitCode,
        calls: log.readAsLinesSync(),
        output: '${result.stdout}${result.stderr}',
      );
    }

    test('keeps the releases that an earlier attempt published', () {
      final result = cleanup(<String, String>{
        'v1.2.3': 'false',
        'v1.2.3-mobile': 'false',
      });

      expect(result.exitCode, 0, reason: result.output);
      expect(result.calls, isEmpty);
      expect(result.output, contains('v1.2.3 is public'));
    });

    test('removes only the draft when the other release is public', () {
      final result = cleanup(<String, String>{
        'v1.2.3': 'true',
        'v1.2.3-mobile': 'false',
      });

      expect(result.exitCode, 0, reason: result.output);
      expect(result.calls, <String>[
        'gh delete v1.2.3',
        'git push --atomic origin :refs/tags/v1.2.3',
      ]);
    });

    test('removes the tag of a release that was never created', () {
      final result = cleanup(<String, String>{'v1.2.3': 'absent'});

      expect(result.exitCode, 0, reason: result.output);
      expect(result.calls, <String>[
        'git push --atomic origin :refs/tags/v1.2.3',
      ]);
    });

    test('keeps everything when GitHub does not answer', () {
      final result = cleanup(<String, String>{'v1.2.3': 'error'});

      expect(result.exitCode, 1);
      expect(result.calls, isEmpty);
      expect(result.output, contains('Could not read the state'));
    });
  }, skip: Platform.isWindows ? 'Bash scripts run on Linux runners' : false);
}
