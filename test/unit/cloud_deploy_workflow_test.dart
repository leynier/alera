import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:yaml/yaml.dart';

void main() {
  final workflow = loadYaml(
    File('.github/workflows/cloud-deploy.yml').readAsStringSync(),
  ) as YamlMap;
  final steps =
      ((workflow['jobs'] as YamlMap)['deploy'] as YamlMap)['steps'] as YamlList;
  YamlMap step(String id) =>
      steps.cast<YamlMap>().singleWhere((step) => step['id'] == id);

  test('a manual rollback never applies a plan that the guard rejected', () {
    expect(step('plan')['run'], contains('validate_tofu_plan.py'));
    expect(
      step('manual_cloud_run')['if'],
      r"${{ always() && env.DEPLOY_MODE == 'rollback' && steps.plan.outcome == 'success' }}",
    );
  });

  test('forward recovery only follows a Worker rollback that failed', () {
    expect(
      step('manual_worker_forward_recovery')['if'],
      r"${{ always() && env.DEPLOY_MODE == 'rollback' && steps.manual_worker.outcome == 'failure' }}",
      reason: 'a skipped rollback must not deploy the current Worker',
    );
  });

  group('capturing the current deployment', () {
    late Directory temp;

    setUp(() {
      temp = Directory.systemTemp.createTempSync('alera-cloud-capture-');
    });

    tearDown(() => temp.deleteSync(recursive: true));

    ({int exitCode, String output, String errors}) capture(
      String mode, {
      required String apiStatus,
    }) {
      final bin = Directory('${temp.path}/bin')..createSync();
      Directory('${temp.path}/edge').createSync();
      final output = File('${temp.path}/output')..writeAsStringSync('');
      final commands = <String, String>{
        'gcloud': 'echo image@sha256:abc',
        'bunx': r'''echo '[{"created_on":"2026-01-01","versions":[{"percentage":100,"version_id":"worker-1"}]}]' ''',
        'curl': 'printf %s "\$FAKE_API_STATUS"',
        'sleep': 'exit 0',
      };
      for (final MapEntry(key: name, value: body) in commands.entries) {
        File('${bin.path}/$name')
            .writeAsStringSync('#!/usr/bin/env bash\n$body\n');
      }
      Process.runSync('chmod', <String>[
        '+x',
        for (final name in commands.keys) '${bin.path}/$name',
      ]);
      final result = Process.runSync(
        'bash',
        <String>['-c', step('current')['run'] as String],
        workingDirectory: temp.path,
        environment: <String, String>{
          'PATH': '${bin.path}:${Platform.environment['PATH'] ?? ''}',
          'DEPLOY_MODE': mode,
          'FAKE_API_STATUS': apiStatus,
          'GCP_PROJECT_ID': 'project',
          'GCP_REGION': 'region',
          'GITHUB_OUTPUT': output.path,
          'PUBLIC_API_URL': 'https://api.example.test',
        },
      );
      return (
        exitCode: result.exitCode,
        output: output.readAsStringSync(),
        errors: result.stderr.toString(),
      );
    }

    test('does not need the production API for a rollback', () {
      final result = capture('rollback', apiStatus: '503');

      expect(result.exitCode, 0, reason: result.errors);
      expect(result.output, contains('previous_image=image@sha256:abc'));
      expect(result.output, contains('previous_worker_version=worker-1'));
    });

    test('still stops a deploy that cannot read the relay state', () {
      final result = capture('deploy', apiStatus: '503');

      expect(result.exitCode, 1);
      expect(result.errors, contains('Cannot determine the current relay'));
    });

    test('captures both relay states for a deploy', () {
      final result = capture('deploy', apiStatus: '426');

      expect(result.exitCode, 0, reason: result.errors);
      expect(result.output, contains('previous_relay_state=enabled'));
      expect(result.output, contains('previous_relay_control_state=worker'));
      expect(result.output, contains('previous_worker_version=worker-1'));
    });
  }, skip: Platform.isWindows ? 'The deployment runs on Linux' : false);
}
