import 'dart:convert';

import 'package:alera/src/features/workbench/infra/terminal_host/alera_cli_sidecar.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_process_launcher.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/logging/log_redaction.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  setUp(resetRegisteredLogSecrets);
  tearDown(resetRegisteredLogSecrets);

  Future<_Started> launch(
    _VersionRunner runner, {
    AleraCliCommand command = const AleraCliCommand(executable: '/opt/alera'),
  }) async {
    _Started? started;
    await DefaultTerminalHostProcessLauncher(
      cliResolver: _FixedResolver(command),
      processRunner: runner,
      startDetached: (executable, arguments, {workingDirectory}) async {
        started = _Started(executable, arguments);
      },
    ).start(
      runtimeDir: '/runtime',
      controlFilePath: '/runtime/host.json',
      config: const TerminalHostConfig(),
    );
    return started!;
  }

  test('starts a host that makes its own token without one', () async {
    final runner = _VersionRunner.answering(<String, Object?>{
      'cliVersion': '1.0.0',
      'startsHostWithoutToken': true,
    });

    final started = await launch(runner);

    expect(started.executable, '/opt/alera');
    expect(started.arguments.first, aleraRuntimeHostCommand);
    expect(started.arguments, contains('/runtime/host.json'));
    expect(started.arguments.contains('--token'), isFalse);
    expect(runner.calls.single, <String>[
      'version',
      '--runtime-dir',
      '/runtime',
      '--json',
    ]);
  });

  test('gives an older host a new token that logs never show', () async {
    final runner = _VersionRunner.answering(<String, Object?>{
      'cliVersion': '0.109.0',
    });

    final tokens = <String>{};
    for (var start = 0; start < 2; start += 1) {
      final arguments = (await launch(runner)).arguments;
      tokens.add(arguments[arguments.indexOf('--token') + 1]);
    }

    // Plain booleans, so a failure does not print a token.
    expect(tokens.length == 2, isTrue);
    for (final token in tokens) {
      expect(token.length >= 43, isTrue);
      expect(redactLogText('started $token').contains(token), isFalse);
    }
  });

  test('exposes no token when the binary does not answer', () async {
    for (final runner in <_VersionRunner>[
      _VersionRunner(() => throw StateError('cannot run')),
      _VersionRunner(
        () => const ProcessRunOutput(exitCode: 1, stdout: '', stderr: 'no'),
      ),
      _VersionRunner(
        () => const ProcessRunOutput(exitCode: 0, stdout: 'x', stderr: ''),
      ),
    ]) {
      final started = await launch(runner);

      expect(started.arguments.contains('--token'), isFalse);
    }
  });

  test('does not ask a host that is built from this checkout', () async {
    final runner = _VersionRunner(() => throw StateError('not expected'));

    final started = await launch(
      runner,
      command: const AleraCliCommand(
        executable: 'cargo',
        prefixArguments: <String>['run', '--'],
      ),
    );

    expect(runner.calls, isEmpty);
    expect(started.arguments.take(3), <String>[
      'run',
      '--',
      aleraRuntimeHostCommand,
    ]);
    expect(started.arguments.contains('--token'), isFalse);
  });
}

final class const _Started(
  final String executable,
  final List<String> arguments,
);

final class const _FixedResolver(final AleraCliCommand _command)
    implements AleraCliResolver {
  @override
  Future<AleraCliCommand> resolve({required String runtimeDir}) async =>
      _command;
}

final class _VersionRunner(final ProcessRunOutput Function() _answer)
    implements ProcessRunnerWithOutputBudget {
  factory answering(Map<String, Object?> version) => _VersionRunner(
    () =>
        ProcessRunOutput(exitCode: 0, stdout: jsonEncode(version), stderr: ''),
  );

  final List<List<String>> calls = <List<String>>[];

  @override
  Future<ProcessRunOutput> runWithOutputBudget(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
    required int maxOutputBytes,
    Duration? timeout,
  }) async {
    calls.add(arguments);
    return _answer();
  }
}
