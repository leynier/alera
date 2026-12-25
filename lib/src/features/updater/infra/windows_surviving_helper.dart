import 'dart:async';
import 'dart:ffi' as ffi;

import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:ffi/ffi.dart';
import 'package:path/path.dart' as p;

typedef WindowsSurvivingHelperStart = Future<StartedProcess> Function(
  String executable,
  List<String> arguments, {
  required String workingDirectory,
});

/// Starts a Windows helper that keeps running after Alera exits.
///
/// `ProcessRunner` puts every child in a job object that Windows closes, and
/// kills, together with Alera, so a helper that waits for Alera to exit must
/// not go through it. `dart:io` cannot start one either: its detached mode has
/// no console, and PowerShell does not run without one. `CREATE_NO_WINDOW`
/// gives the helper a hidden console.
///
/// The program always runs from its full path. Windows would look for a bare
/// name in Alera's folder and in the current one first, which can be a
/// repository with its own `powershell.exe`.
///
/// The output of the helper is not captured.
Future<StartedProcess> startWindowsSurvivingHelper(
  String executable,
  List<String> arguments, {
  required String workingDirectory,
}) async {
  final kernel32 = ffi.DynamicLibrary.open('kernel32.dll');
  final createProcess = kernel32
      .lookupFunction<_CreateProcessNative, _CreateProcess>('CreateProcessW');
  final getSystemDirectory = kernel32
      .lookupFunction<
        ffi.Uint32 Function(ffi.Pointer<Utf16>, ffi.Uint32),
        int Function(ffi.Pointer<Utf16>, int)
      >('GetSystemDirectoryW');
  final terminateProcess = kernel32
      .lookupFunction<
        ffi.Int32 Function(ffi.IntPtr, ffi.Uint32),
        int Function(int, int)
      >('TerminateProcess');
  final waitForSingleObject = kernel32
      .lookupFunction<
        ffi.Uint32 Function(ffi.IntPtr, ffi.Uint32),
        int Function(int, int)
      >('WaitForSingleObject');
  final getExitCodeProcess = kernel32
      .lookupFunction<
        ffi.Int32 Function(ffi.IntPtr, ffi.Pointer<ffi.Uint32>),
        int Function(int, ffi.Pointer<ffi.Uint32>)
      >('GetExitCodeProcess');
  final closeHandle = kernel32
      .lookupFunction<ffi.Int32 Function(ffi.IntPtr), int Function(int)>(
        'CloseHandle',
      );

  final (handle, processId) = using((arena) {
    final systemDirectory = arena<ffi.Uint16>(_maxPath).cast<Utf16>();
    final length = getSystemDirectory(systemDirectory, _maxPath);
    if (length == 0 || length >= _maxPath) {
      throw StateError('Windows did not report its system folder.');
    }
    final program = windowsHelperProgram(
      executable,
      systemDirectory: systemDirectory.toDartString(length: length),
    );
    final startup = arena<_StartupInfo>();
    startup.ref.cb = ffi.sizeOf<_StartupInfo>();
    final process = arena<_ProcessInformation>();
    final created = createProcess(
      program.toNativeUtf16(allocator: arena),
      windowsCommandLine(program, arguments).toNativeUtf16(allocator: arena),
      ffi.nullptr,
      ffi.nullptr,
      0,
      _createNoWindow,
      ffi.nullptr,
      workingDirectory.toNativeUtf16(allocator: arena),
      startup,
      process,
    );
    if (created == 0) {
      throw StateError('Windows could not start $program.');
    }
    closeHandle(process.ref.thread);
    return (process.ref.process, process.ref.processId);
  });

  final exitCode = Completer<int>();
  Timer.periodic(const Duration(milliseconds: 100), (timer) {
    if (waitForSingleObject(handle, 0) == _waitTimeout) {
      return;
    }
    timer.cancel();
    exitCode.complete(
      using((arena) {
        final code = arena<ffi.Uint32>();
        return getExitCodeProcess(handle, code) == 0 ? -1 : code.value;
      }),
    );
    closeHandle(handle);
  });
  return StartedProcess(
    stdinWrite: (_) {},
    stdout: const Stream<List<int>>.empty(),
    stderr: const Stream<List<int>>.empty(),
    pid: processId,
    exitCode: exitCode.future,
    kill: ([_]) => !exitCode.isCompleted && terminateProcess(handle, 1) != 0,
  );
}

/// The full path of the program a helper runs with.
String windowsHelperProgram(
  String executable, {
  required String systemDirectory,
}) {
  if (executable == 'powershell.exe') {
    return p.windows.join(
      systemDirectory,
      'WindowsPowerShell',
      'v1.0',
      'powershell.exe',
    );
  }
  if (p.windows.isAbsolute(executable)) {
    return executable;
  }
  throw ArgumentError.value(executable, 'executable', 'is not a full path');
}

/// Joins [arguments] so the C runtime rules of the child split them back into
/// the same strings. No shell reads this line, so `&`, `^` and `%` are plain
/// text.
String windowsCommandLine(String executable, List<String> arguments) {
  return <String>[executable, ...arguments].map(_quoteArgument).join(' ');
}

String _quoteArgument(String argument) {
  if (argument.isNotEmpty && !argument.contains(RegExp(r'[ \t\n\v"]'))) {
    return argument;
  }
  // Backslashes are literal except before a quote, where each one is doubled.
  final escaped = argument
      .replaceAllMapped(RegExp(r'(\\*)"'), (match) => '${match[1]! * 2}\\"')
      .replaceFirstMapped(RegExp(r'\\+$'), (match) => match[0]! * 2);
  return '"$escaped"';
}

const int _createNoWindow = 0x08000000;
const int _waitTimeout = 0x102;
const int _maxPath = 260;

typedef _CreateProcessNative = ffi.Int32 Function(
  ffi.Pointer<Utf16> applicationName,
  ffi.Pointer<Utf16> commandLine,
  ffi.Pointer<ffi.Void> processAttributes,
  ffi.Pointer<ffi.Void> threadAttributes,
  ffi.Int32 inheritHandles,
  ffi.Uint32 creationFlags,
  ffi.Pointer<ffi.Void> environment,
  ffi.Pointer<Utf16> currentDirectory,
  ffi.Pointer<_StartupInfo> startupInfo,
  ffi.Pointer<_ProcessInformation> processInformation,
);
typedef _CreateProcess = int Function(
  ffi.Pointer<Utf16> applicationName,
  ffi.Pointer<Utf16> commandLine,
  ffi.Pointer<ffi.Void> processAttributes,
  ffi.Pointer<ffi.Void> threadAttributes,
  int inheritHandles,
  int creationFlags,
  ffi.Pointer<ffi.Void> environment,
  ffi.Pointer<Utf16> currentDirectory,
  ffi.Pointer<_StartupInfo> startupInfo,
  ffi.Pointer<_ProcessInformation> processInformation,
);

/// `STARTUPINFOW`. Only the size is set.
final class _StartupInfo extends ffi.Struct {
  @ffi.Uint32()
  external int cb;
  external ffi.Pointer<Utf16> reserved;
  external ffi.Pointer<Utf16> desktop;
  external ffi.Pointer<Utf16> title;
  @ffi.Array(8)
  external ffi.Array<ffi.Uint32> positionSizeAndFlags;
  @ffi.Uint16()
  external int showWindow;
  @ffi.Uint16()
  external int reservedByteCount;
  external ffi.Pointer<ffi.Uint8> reservedBytes;
  @ffi.IntPtr()
  external int standardInput;
  @ffi.IntPtr()
  external int standardOutput;
  @ffi.IntPtr()
  external int standardError;
}

/// `PROCESS_INFORMATION`.
final class _ProcessInformation extends ffi.Struct {
  @ffi.IntPtr()
  external int process;
  @ffi.IntPtr()
  external int thread;
  @ffi.Uint32()
  external int processId;
  @ffi.Uint32()
  external int threadId;
}
