import 'dart:io';

import 'package:alera/src/features/updater/infra/windows_surviving_helper.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test('opens a console for the helper through start', () {
    expect(
      windowsSurvivingHelperArguments('powershell.exe', <String>[
        '-File',
        r'C:\Some User\helper.ps1',
        '42',
      ]),
      <String>[
        '/c',
        'start',
        '',
        '/min',
        'powershell.exe',
        '-WindowStyle',
        'Hidden',
        '-File',
        r'C:\Some User\helper.ps1',
        '42',
      ],
    );
  });

  test('runs a PowerShell helper from a path with spaces', () async {
    final directory = await Directory.systemTemp.createTemp('alera helper & ');
    addTearDown(() => directory.delete(recursive: true));
    final script = File(p.join(directory.path, 'helper.ps1'));
    await script.writeAsString(
      r"param([string]$Out) Set-Content -LiteralPath $Out -Value 'ready'",
    );
    final output = File(p.join(directory.path, 'helper.ready'));

    await startWindowsSurvivingHelper('powershell.exe', <String>[
      '-NoProfile',
      '-NonInteractive',
      '-ExecutionPolicy',
      'Bypass',
      '-File',
      script.path,
      output.path,
    ], workingDirectory: directory.parent.path);

    final deadline = DateTime.now().add(const Duration(seconds: 60));
    while (!output.existsSync() && DateTime.now().isBefore(deadline)) {
      await Future.pause(const Duration(milliseconds: 100));
    }
    expect(output.existsSync(), isTrue);
  }, skip: Platform.isWindows ? false : 'Windows only');
}
