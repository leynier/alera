import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:yaml/yaml.dart';

String workflowJob(String yaml, String jobId) {
  final lines = yaml.replaceAll('\r\n', '\n').split('\n');
  final start = lines.indexWhere((line) => line == '  $jobId:');
  expect(start, greaterThanOrEqualTo(0), reason: 'missing job $jobId');
  var end = lines.length;
  final nextJob = RegExp(r'^  [A-Za-z0-9_-]+:\s*$');
  for (var i = start + 1; i < lines.length; i++) {
    if (nextJob.hasMatch(lines[i])) {
      end = i;
      break;
    }
  }
  return lines.sublist(start, end).join('\n');
}

void main() {
  test('checks the file length of every change, not only of Dart changes', () {
    final job = workflowJob(
      File('.github/workflows/pr.yml').readAsStringSync(),
      'static',
    );
    final steps = job.split(RegExp(r'\n(?=\s+- )'));
    final ratchet = steps.singleWhere(
      (step) => step.contains('- name: Max lines ratchet'),
    );
    expect(ratchet, isNot(contains('if:')));
    final setupDart = steps.singleWhere(
      (step) => step.contains('dart-lang/setup-dart'),
    );
    expect(
      setupDart,
      contains("if: needs.changes.outputs.static_dart != 'true'"),
      reason: 'a Rust-only change has no Flutter workspace to bring Dart',
    );
  });

  test('skips redundant PR Checks jobs and still gates on pr-ready', () {
    final pr = File('.github/workflows/pr.yml').readAsStringSync();
    final hostCompat = File('tool/ci/host_compatibility.sh').readAsStringSync();
    final rustChecks = File('.github/actions/setup-rust-checks/action.yml')
        .readAsStringSync();
    final rustTests = File('tool/ci/run_rust_workspace_tests.sh')
        .readAsStringSync();
    final selectJobs = File('.github/actions/select-ci-jobs/action.yml')
        .readAsStringSync();
    final rustTestJob = workflowJob(pr, 'rust-test');
    final rustClippyJob = workflowJob(pr, 'rust-clippy');

    expect(pr, contains('./.github/actions/select-ci-jobs'));
    expect(selectJobs, contains('tool/ci/select_ci_jobs.dart'));
    expect(pr, contains('needs.changes.outputs.rust == \'true\''));
    expect(pr, contains('needs.changes.outputs.test == \'true\''));
    expect(pr, contains('CHANGES_RESULT'));
    expect(pr, contains('RUST_TEST_RESULT'));
    expect(pr, contains('RUST_CLIPPY_RESULT'));
    expect(
      RegExp(r'^\s+needs:', multiLine: true).hasMatch(rustTestJob),
      isFalse,
      reason:
          'rust test is the create→done critical path and must not wait '
          'for the path-filter job or the Flutter fan-out',
    );
    expect(rustClippyJob, contains('needs: changes'));
    expect(
      pr,
      contains(r'[ "$result" != "success" ] && [ "$result" != "skipped" ]'),
    );
    expect(pr, contains('flutter test --no-pub --coverage'));
    expect(pr, contains('Previous host conformance'));
    expect(hostCompat, contains(r'alera-runtime-${previous_version}'));
    expect(
      hostCompat,
      contains(
        'd0f29c75c2163e3764d7fbf2bb4e605007f2447a890e5bf1190f359516d86d13',
      ),
    );
    expect(hostCompat, contains('reports crate version 0.1.0'));
    expect(hostCompat, isNot(contains('cargo build --locked -p alera-cli')));
    final hostCompatTest = File(
      'rust/alera-cli/tests/host_version_compatibility.rs',
    ).readAsStringSync();
    expect(
      hostCompatTest,
      contains('V049_PUBLISHED_HOST_VERSION: &str = "0.1.0"'),
    );
    expect(
      hostCompatTest,
      contains(
        'V049_PUBLISHED_HOST_COMMIT: &str = "17a183f51debfc29114c0e682bc917ed4cdc58ae"',
      ),
    );
    expect(rustChecks, contains('tool/ci/run_rust_workspace_tests.sh'));
    final rustRunner = File('tool/ci/rust_test_runner.sh').readAsStringSync();
    expect(rustTests, contains('tool/ci/rust_test_runner.sh'));
    expect(
      rustRunner,
      contains(
        r'orchestration_review_regressions-*) exec "$@" --test-threads=1',
      ),
    );
    expect(rustTests, contains('--lib --bins --tests'));
    expect(rustChecks, contains('ALERA_BUILD_COMMIT=unknown'));
    expect(rustChecks, contains('tool/ci/test_rust_build_cache.sh'));
    final cargoTests = rustTests
        .split('\n')
        .map((line) => line.trim())
        .where((line) => line.startsWith('cargo test'))
        .toList(growable: false);
    expect(
      cargoTests,
      hasLength(1),
      reason: 'a second target selection recompiles the shared crates',
    );
    for (final command in cargoTests) {
      expect(command, contains('--workspace'));
      expect(command, contains('--locked'));
      expect(command, isNot(contains('--exclude')));
      expect(command, isNot(contains('--doc')));
      expect(command, isNot(contains('-p alera-cli')));
    }
    expect(hostCompat, contains('run_rust_workspace_tests.sh" --ignored'));
    expect(hostCompat, isNot(contains(r'cargo test \')));
  });

  test('warms Rust source changes by compiling the PR test graph', () {
    final warm = File('.github/workflows/warm-rust-cache.yml')
        .readAsStringSync();
    final checks = File('.github/actions/setup-rust-checks/action.yml')
        .readAsStringSync();
    final warmRust = workflowJob(warm, 'warm-rust');
    expect(warm, contains("- 'rust/**'"));
    expect(warm, contains("- 'tool/ci/run_rust_workspace_tests.sh'"));
    expect(warm, contains("- 'tool/ci/test_rust_build_cache.sh'"));
    expect(warmRust, contains('check: test-build'));
    expect(checks, contains('tool/ci/run_rust_workspace_tests.sh --no-run'));
  });

  test('Rust-only pushes warm Rust without desktop builds', () {
    final rust = loadYaml(
      File('.github/workflows/warm-rust-cache.yml').readAsStringSync(),
    ) as YamlMap;
    final desktop = loadYaml(
      File('.github/workflows/warm-cache.yml').readAsStringSync(),
    ) as YamlMap;
    final rustPush = rust['on']['push'] as YamlMap;
    final desktopEvents = desktop['on'] as YamlMap;
    final desktopPaths = desktopEvents['push']['paths'] as YamlList;

    expect(rustPush['branches'], contains('dev'));
    expect(rustPush['paths'], contains('rust/**'));
    expect(rustPush['paths'], contains('makefile'));
    expect(desktopPaths.where((path) => '$path'.startsWith('rust/')), isEmpty);
    expect(
      desktopPaths.where((path) => '$path'.startsWith('tool/ci/')),
      isEmpty,
    );
    expect(desktopPaths, contains('pubspec.lock'));
    expect(desktopEvents.containsKey('schedule'), isTrue);
    expect(desktopEvents.containsKey('workflow_dispatch'), isTrue);
    expect(
      desktop['jobs']['warm-rust']['if'],
      "github.event_name != 'push'",
      reason: 'the separate Rust workflow owns push warming',
    );
    expect((rust['jobs'] as YamlMap).keys, ['warm-rust']);
    final scheduledChecks = desktop['jobs']['warm-rust']['strategy']['matrix'];
    final pushChecks = rust['jobs']['warm-rust']['strategy']['matrix'];
    expect(pushChecks, scheduledChecks);
  });

  test('mobile checks wait for ALSA before the parallel test run', () {
    final pr = loadYaml(
      File('.github/workflows/pr.yml').readAsStringSync(),
    ) as YamlMap;
    final steps = (pr['jobs']['mobile']['steps'] as YamlList).cast<YamlMap>();
    final alsa = steps.indexWhere((s) => s['name'] == 'Install ALSA headers');
    final setup = steps.indexWhere(
      (s) => s['name'] == 'Setup Flutter workspace',
    );
    final wait = steps.indexWhere((s) => s['wait'] == steps[alsa]['id']);
    final group = steps.indexWhere((s) => s.containsKey('parallel'));
    expect(steps[alsa]['background'], isTrue);
    expect(alsa, lessThan(setup));
    expect(wait, greaterThan(setup));
    expect(group, greaterThan(wait));
    final checks = (steps[group]['parallel'] as YamlList).cast<YamlMap>();
    expect([for (final s in checks) s['name']], ['Format', 'Analyze', 'Test']);
    // A concurrent implicit pub get would rewrite package_config.json while
    // the other checks read it.
    for (final check in checks.where((s) => s['name'] != 'Format')) {
      expect(check['run'], contains('--no-pub'));
    }
  });

  test('branch-filtered pull request workflows cover dev and main', () {
    for (final name in ['mobile-build.yml', 'windows-pty-job.yml']) {
      final workflow = loadYaml(
        File('.github/workflows/$name').readAsStringSync(),
      ) as YamlMap;
      final branches = workflow['on']['pull_request']['branches'] as YamlList;
      expect(branches, containsAll(['dev', 'main']), reason: name);
    }
  });

  test('pushes to main open the main into dev sync and start its checks', () {
    final source = File('.github/workflows/sync-dev.yml').readAsStringSync();
    final workflow = loadYaml(source) as YamlMap;
    final push = workflow['on']['push'] as YamlMap;
    final job = workflow['jobs']['sync'] as YamlMap;

    expect(push['branches'], ['main']);
    expect(workflow['permissions'], {'contents': 'read'});
    expect(job['permissions']['pull-requests'], 'write');
    expect(job['permissions']['actions'], 'write');
    expect(source, contains('compare/dev...main'));
    expect(source, contains('--base dev'));
    expect(source, contains('--head main'));
    expect(source, contains('gh workflow run pr.yml'));
    expect(source, contains('--ref main'));
    expect(
      source,
      contains('gh pr merge "\$pr_url" --repo "\$GH_REPO" --auto --merge'),
    );
    expect(job['permissions']['contents'], 'write');
    expect(source, contains('merge commit'));
  });
}
