import 'dart:io';

import 'package:alera/src/features/updater/infra/windows_surviving_helper.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test('quotes arguments for the child and leaves shell characters alone', () {
    expect(
      windowsCommandLine('powershell.exe', <String>[
        '-File',
        r'D:\R&D\100%\^helper.ps1',
        r'C:\Some User\a&b.ps1',
        r'C:\Some User\',
        r'say \"hi"',
        '',
        '42',
      ]),
      r'powershell.exe -File D:\R&D\100%\^helper.ps1 '
      r'"C:\Some User\a&b.ps1" "C:\Some User\\" "say \\\"hi\"" "" 42',
    );
  });

  group('a PowerShell helper', () {
    late Directory root;

    setUp(() {
      root = Directory.systemTemp.createTempSync('alera-helper-');
    });

    tearDown(() => root.deleteSync(recursive: true));

    for (final name in <String>['R&D', 'R & D', r'100%^(a)', 'plain']) {
      test('gets its paths unchanged from a folder named $name', () async {
        final directory = Directory(p.join(root.path, name))..createSync();
        final script = File(p.join(directory.path, 'helper.ps1'))
          ..writeAsStringSync(
            r'param([string]$Out) '
            r"Set-Content -LiteralPath $Out -Value 'ready'; exit 7",
          );
        final output = File(p.join(directory.path, 'helper.ready'));

        final helper = await startWindowsSurvivingHelper(
          'powershell.exe',
          <String>[
            '-NoProfile',
            '-NonInteractive',
            '-ExecutionPolicy',
            'Bypass',
            '-File',
            script.path,
            output.path,
          ],
          workingDirectory: directory.path,
        );

        expect(await helper.exitCode, 7);
        expect(output.existsSync(), isTrue);
        expect(helper.kill(), isFalse);
      });
    }

    test('ends when it is killed', () async {
      final helper = await startWindowsSurvivingHelper(
        'powershell.exe',
        <String>['-NoProfile', '-Command', 'Start-Sleep -Seconds 120'],
        workingDirectory: root.path,
      );

      expect(helper.kill(), isTrue);
      expect(await helper.exitCode, 1);
    });
  }, skip: Platform.isWindows ? false : 'Windows only');
}
