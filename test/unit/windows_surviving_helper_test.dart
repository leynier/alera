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

  test('runs PowerShell from the system folder and no bare name', () {
    const system = r'C:\Windows\System32';
    expect(
      windowsHelperProgram('powershell.exe', systemDirectory: system),
      r'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe',
    );
    expect(
      windowsHelperProgram(r'D:\Tools\helper.exe', systemDirectory: system),
      r'D:\Tools\helper.exe',
    );
    for (final name in <String>['cmd.exe', r'tools\helper.exe']) {
      expect(
        () => windowsHelperProgram(name, systemDirectory: system),
        throwsArgumentError,
      );
    }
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

    test('ignores a powershell.exe in the current folder', () async {
      // Any program that is not PowerShell shows which file ran.
      final system = p.join(Platform.environment['SystemRoot']!, 'System32');
      File(p.join(system, 'where.exe'))
          .copySync(p.join(root.path, 'powershell.exe'));
      final previous = Directory.current;
      Directory.current = root;
      addTearDown(() => Directory.current = previous);

      final helper = await startWindowsSurvivingHelper(
        'powershell.exe',
        <String>['-NoProfile', '-Command', 'exit 7'],
        workingDirectory: root.path,
      );

      expect(await helper.exitCode, 7);
    });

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
