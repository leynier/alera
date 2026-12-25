import 'dart:async';
import 'dart:io';

import 'package:alera/src/shared/infra/process/process_runner.dart';

typedef WindowsSurvivingHelperStart = Future<StartedProcess> Function(
  String executable,
  List<String> arguments, {
  required String workingDirectory,
});

/// Starts a Windows helper that keeps running after Alera exits.
///
/// `ProcessRunner` puts every child in a job object that Windows closes, and
/// kills, together with Alera, so a helper that waits for Alera to exit must
/// not go through it.
///
/// The exit code of the helper is unknown: the returned process only stands for
/// the shell that opened it.
Future<StartedProcess> startWindowsSurvivingHelper(
  String executable,
  List<String> arguments, {
  required String workingDirectory,
}) async {
  final shell = await Process.start(
    Platform.environment['ComSpec'] ?? 'cmd.exe',
    windowsSurvivingHelperArguments(executable, arguments),
    workingDirectory: workingDirectory,
    mode: ProcessStartMode.detached,
  );
  return StartedProcess(
    stdinWrite: (_) {},
    stdout: const Stream<List<int>>.empty(),
    stderr: const Stream<List<int>>.empty(),
    pid: shell.pid,
    exitCode: Completer<int>().future,
    kill: ([_]) => false,
  );
}

/// PowerShell does not run at all in a detached process, because it has no
/// console there. `start` opens one for it, minimized until PowerShell hides it.
List<String> windowsSurvivingHelperArguments(
  String executable,
  List<String> arguments,
) => <String>[
  '/c',
  'start',
  '',
  '/min',
  executable,
  '-WindowStyle',
  'Hidden',
  ...arguments,
];
