/// Frames per second and CPU of the small animations that run for as long as
/// agents and checks do.
///
/// Nothing but the animations asks for a frame here, so the frame rate is the
/// one they cause:
///
///     flutter run --profile -d linux -t integration_test/small_animation_benchmark.dart
///
/// It prints one line per case and exits. It is an app of its own because a
/// test binding schedules frames by other rules than the shipped app. It uses
/// only widgets that existed before the shared animation clock, so the
/// same file also measures an older revision.
library;

import 'dart:io';

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/feedback/alera_shimmer_text.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/pull_requests/presentation/pull_request_check_icon.dart';
import 'package:alera/src/features/workbench/presentation/widgets/agent_run_state_indicator.dart';
import 'package:material_ui/material_ui.dart';

const _samples = 5;
const _sample = Duration(seconds: 2);

double? _processCpuSeconds() {
  if (!Platform.isLinux) {
    return null;
  }
  final stat = File('/proc/self/stat').readAsStringSync();
  final fields = stat.substring(stat.lastIndexOf(')') + 2).split(' ');
  return (int.parse(fields[11]) + int.parse(fields[12])) / 100;
}

Widget _agent(int index) => AgentRunStateIndicator(
  status: AgentStatusEntry(
    terminalSessionId: 'tab-$index',
    workspaceId: 'workspace-$index',
    tabId: 'tab-$index',
    agentType: .codex,
    state: .working,
    prompt: '',
    updatedAt: .utc(2026),
    stateStartedAt: .utc(2026),
  ),
);

const _check = PullRequestCheckIcon(status: .inProgress, conclusion: .pending);
const _shimmer = AleraShimmerScope(child: AleraShimmerText(text: 'Working'));

Future<void> main() async {
  var frames = 0;
  WidgetsFlutterBinding.ensureInitialized().addPersistentFrameCallback(
    (_) => frames += 1,
  );

  for (final (name, children) in <(String, List<Widget>)>[
    ('nothing working', const <Widget>[Text('idle')]),
    ('1 working agent', <Widget>[_agent(0)]),
    ('5 working agents', List<Widget>.generate(5, _agent)),
    ('20 working agents', List<Widget>.generate(20, _agent)),
    ('1 running check', const <Widget>[_check]),
    ('1 shimmer', const <Widget>[_shimmer]),
    (
      '20 agents, 1 check and 1 shimmer',
      <Widget>[...List<Widget>.generate(20, _agent), _check, _shimmer],
    ),
    (
      '1 running check scrolled away',
      const <Widget>[
        SizedBox(
          height: 20,
          child: SingleChildScrollView(
            child: Column(children: <Widget>[SizedBox(height: 60), _check]),
          ),
        ),
      ],
    ),
  ]) {
    runApp(
      MaterialApp(
        key: ValueKey<String>(name),
        debugShowCheckedModeBanner: false,
        theme: aleraDarkTheme,
        home: Scaffold(body: Column(children: children)),
      ),
    );
    final rates = <double>[];
    final loads = <double>[];
    await Future<void>.delayed(const Duration(seconds: 1));
    for (var i = 0; i < _samples; i++) {
      final framesBefore = frames;
      final cpuBefore = _processCpuSeconds();
      final watch = Stopwatch()..start();
      await Future<void>.delayed(_sample);
      final seconds = watch.elapsedMicroseconds / 1000000;
      rates.add((frames - framesBefore) / seconds);
      if (cpuBefore != null) {
        loads.add((_processCpuSeconds()! - cpuBefore) * 100 / seconds);
      }
    }
    // ignore: avoid_print
    print(
      '$name: ${_summary(rates)} frames/s'
      '${loads.isEmpty ? '' : ', cpu ${_summary(loads)} % of a core'}',
    );
  }
  exit(0);
}

String _summary(List<double> values) {
  final sorted = <double>[...values]..sort();
  return '${sorted[sorted.length ~/ 2].toStringAsFixed(1)} '
      '(${sorted.first.toStringAsFixed(1)} to '
      '${sorted.last.toStringAsFixed(1)})';
}
