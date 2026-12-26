import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:alera/src/core/build_flavor.dart';

import 'package:alera/src/features/workbench/infra/terminal_host/alera_cli_sidecar.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/logging/app_logger.dart';
import 'package:alera/src/shared/infra/logging/log_redaction.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:alera/src/shared/infra/process/rust_process_runner.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

const _compiledRuntimeArchivePublicKey = String.fromEnvironment(
  'ALERA_UPDATE_MANIFEST_PUBLIC_KEY',
);

/// The field of `alera version --json` that says the binary makes its own token.
const _startsHostWithoutTokenKey = 'startsHostWithoutToken';
const _versionProbeTimeout = Duration(seconds: 10);
const _versionProbeOutputBytes = 64 * 1024;

abstract interface class TerminalHostProcessLauncher {
  /// Starts a host that publishes its port and token in [controlFilePath].
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required TerminalHostConfig config,
  });
}

typedef DetachedProcessStarter = Future<void> Function(
  String executable,
  List<String> arguments, {
  String? workingDirectory,
});

final class DefaultTerminalHostProcessLauncher({
  AleraCliResolver? cliResolver,
  final ProcessRunnerWithOutputBudget _processRunner =
      const RustProcessRunner(),
  final DetachedProcessStarter _startDetached = _startDetachedHost,
}) implements TerminalHostProcessLauncher {
  this : _cliResolver = cliResolver ?? DefaultAleraCliResolver();

  final AleraCliResolver _cliResolver;

  @override
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required TerminalHostConfig config,
  }) async {
    final command = await _cliResolver.resolve(runtimeDir: runtimeDir);
    final needsToken = await _needsTokenArgument(command, runtimeDir);
    await _startDetached(command.executable, <String>[
      ...command.prefixArguments,
      aleraRuntimeHostCommand,
      '--runtime-dir',
      runtimeDir,
      '--control-file',
      controlFilePath,
      if (needsToken) ...<String>['--token', _newLegacyToken()],
      '--empty-shutdown-delay-seconds',
      config.emptyShutdownDelaySeconds.toString(),
      '--detached-session-shutdown-delay-seconds',
      config.detachedSessionShutdownDelaySeconds.toString(),
      '--scrollback-bytes',
      config.scrollbackBytes.toString(),
      if (config.crashReporting) '--crash-reporting',
    ], workingDirectory: command.workingDirectory);
  }

  /// Whether the binary is an older one, which exits without `--token`.
  ///
  /// Other local users can read a process's arguments, so the token goes there
  /// only for a binary that answered and did not say it makes its own. One that
  /// did not answer gets none: a host that fails to start is reported, and a
  /// token given away is not.
  Future<bool> _needsTokenArgument(
    AleraCliCommand command,
    String runtimeDir,
  ) async {
    if (command.prefixArguments.isNotEmpty) {
      // Built from this checkout, so it is as new as the app.
      return false;
    }
    try {
      final result = await _processRunner.runWithOutputBudget(
        command.executable,
        <String>['version', '--runtime-dir', runtimeDir, '--json'],
        workingDirectory: command.workingDirectory,
        maxOutputBytes: _versionProbeOutputBytes,
        timeout: _versionProbeTimeout,
      );
      if (result.exitCode != 0) {
        return false;
      }
      return switch (jsonDecode(result.stdout)) {
        final Map<String, Object?> version =>
          version[_startsHostWithoutTokenKey] != true,
        _ => false,
      };
    } on Object catch (error, stackTrace) {
      AppLogger.recordError(
        error,
        stackTrace,
        context: 'TerminalHostProcessLauncher',
      );
      return false;
    }
  }
}

String _newLegacyToken() {
  final random = Random.secure();
  final token = base64UrlEncode(
    List<int>.generate(32, (_) => random.nextInt(256)),
  );
  registerLogSecret(token);
  return token;
}

// coverage:ignore-start
Future<void> _startDetachedHost(
  String executable,
  List<String> arguments, {
  String? workingDirectory,
}) async {
  await Process.start(
    executable,
    arguments,
    workingDirectory: workingDirectory,
    mode: ProcessStartMode.detached,
    environment: await _terminalHostEnvironment(),
  );
}

Future<Map<String, String>> _terminalHostEnvironment() async {
  final environment = <String, String>{
    'ALERA_TERMINAL_HOST': '1',
    // The sidecar tags its crash reports with this so dev noise can be filtered
    // out in Sentry; it cannot infer the flavor of the app that launched it.
    'ALERA_FLAVOR': kAleraFlavor,
  };
  if (_compiledRuntimeArchivePublicKey.isNotEmpty) {
    environment['ALERA_RUNTIME_ARCHIVE_PUBLIC_KEY'] =
        _compiledRuntimeArchivePublicKey;
  }
  final support = await getApplicationSupportDirectory();
  environment['ALERA_WHISPER_MODEL_ROOT'] = p.join(
    support.path,
    'models',
    'ai-dictation',
  );
  return environment;
}

// coverage:ignore-end
