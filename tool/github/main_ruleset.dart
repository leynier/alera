import 'dart:convert';
import 'dart:io';

/// The branch every release starts from. Only squash merges land on it.
const releaseBranch = 'main';

/// The default branch pull requests target. It also takes merge commits, so
/// `main` can be merged back into it after a release or a `dev` merge without
/// rewriting its history.
const integrationBranch = 'dev';

Map<String, Object> desiredMainRuleset({required int githubActionsAppId}) =>
    _protectedBranchRuleset(
      name: 'protect main',
      branch: releaseBranch,
      allowedMergeMethods: const ['squash'],
      githubActionsAppId: githubActionsAppId,
    );

Map<String, Object> desiredDevRuleset({required int githubActionsAppId}) =>
    _protectedBranchRuleset(
      name: 'protect dev',
      branch: integrationBranch,
      allowedMergeMethods: const ['squash', 'merge'],
      githubActionsAppId: githubActionsAppId,
    );

Map<String, Object> _protectedBranchRuleset({
  required String name,
  required String branch,
  required List<String> allowedMergeMethods,
  required int githubActionsAppId,
}) => {
  'name': name,
  'target': 'branch',
  'enforcement': 'active',
  'bypass_actors': <Object>[],
  'conditions': {
    'ref_name': {
      'include': ['refs/heads/$branch'],
      'exclude': <String>[],
    },
  },
  'rules': [
    {'type': 'deletion'},
    {'type': 'non_fast_forward'},
    {
      'type': 'pull_request',
      'parameters': {
        'allowed_merge_methods': allowedMergeMethods,
        'dismiss_stale_reviews_on_push': false,
        'require_code_owner_review': false,
        'require_extra_approval_for_unattributed_changes': true,
        'require_last_push_approval': false,
        'required_approving_review_count': 0,
        'required_review_thread_resolution': true,
        'required_reviewers': <Object>[],
      },
    },
    {
      'type': 'required_status_checks',
      'parameters': {
        'do_not_enforce_on_create': false,
        'required_status_checks': [
          {'context': 'pr-ready', 'integration_id': githubActionsAppId},
        ],
        'strict_required_status_checks_policy': false,
      },
    },
  ],
};

Future<void> main(List<String> arguments) async {
  final options = _Options.parse(arguments);
  final repository = options.repository;
  final repositoryInfo = _jsonObject(
    jsonDecode(await _ghApi('repos/$repository')),
    'repository',
  );
  if (repositoryInfo['default_branch'] != integrationBranch) {
    throw StateError(
      '$repository does not use $integrationBranch as its default branch.',
    );
  }

  await _verifyWriterOnMain(repository);
  await _verifyDryRun(repository, options.dryRunRunId);

  final githubActionsAppId = _appId(
    await _ghApi('apps/github-actions'),
    'github-actions',
  );
  final desired = [
    desiredMainRuleset(githubActionsAppId: githubActionsAppId),
    desiredDevRuleset(githubActionsAppId: githubActionsAppId),
  ];
  final existing = _jsonList(
    jsonDecode(await _ghApi('repos/$repository/rulesets')),
    'rulesets',
  );
  final managedNames = {for (final ruleset in desired) ruleset['name']};
  if (existing.any((ruleset) => !managedNames.contains(ruleset['name']))) {
    throw StateError(
      'Unexpected repository rulesets. '
      'Review the live rulesets before applying anything.',
    );
  }

  for (final ruleset in desired) {
    final match = existing.where((live) => live['name'] == ruleset['name']);
    await _applyRuleset(
      repository,
      ruleset,
      id: match.isEmpty ? null : match.single['id'],
      apply: options.apply,
    );
  }
  if (options.apply) {
    await _verifyEffectiveRules(repository, releaseBranch);
    await _verifyEffectiveRules(repository, integrationBranch);
  }
}

Future<void> _applyRuleset(
  String repository,
  Map<String, Object> desired, {
  required Object? id,
  required bool apply,
}) async {
  final name = desired['name'];
  if (id != null) {
    final current = _jsonObject(
      jsonDecode(await _ghApi('repos/$repository/rulesets/$id')),
      'ruleset',
    );
    if (_sameManagedRuleset(current, desired)) {
      stdout.writeln('The active $name ruleset already matches.');
      return;
    }
  }
  if (!apply) {
    stdout.writeln(
      id == null
          ? 'Preflight passed. $name does not exist yet; no ruleset was changed.'
          : 'The active $name ruleset differs from the desired payload.',
    );
    stdout.writeln(const JsonEncoder.withIndent('  ').convert(desired));
    stdout.writeln(
      'Re-run with --apply only after reviewing this payload and the dry-run.',
    );
    return;
  }
  final written = _jsonObject(
    jsonDecode(
      await _ghApi(
        id == null
            ? 'repos/$repository/rulesets'
            : 'repos/$repository/rulesets/$id',
        method: id == null ? 'POST' : 'PUT',
        body: desired,
      ),
    ),
    'written ruleset',
  );
  if (!_sameManagedRuleset(written, desired)) {
    throw StateError(
      'GitHub wrote a $name ruleset that does not match the payload.',
    );
  }
  stdout.writeln(id == null ? 'Activated $name.' : 'Updated $name.');
}

Future<void> _verifyWriterOnMain(String repository) async {
  final response = _jsonObject(
    jsonDecode(
      await _ghApi(
        'repos/$repository/contents/.github/workflows/release-cut.yml?ref=main',
      ),
    ),
    'release workflow',
  );
  final encoded = response['content'];
  if (encoded is! String) {
    throw const FormatException('Workflow has no content.');
  }
  final workflow = utf8.decode(base64.decode(encoded.replaceAll('\n', '')));
  const requiredMarkers = [
    'prepare_version_pr:',
    'prepared_release.dart inspect',
    'Publish merged version PR',
    'git push --atomic origin "\${tag_refspecs[@]}"',
  ];
  for (final marker in requiredMarkers) {
    if (!workflow.contains(marker)) {
      throw StateError('origin/main is missing release writer marker: $marker');
    }
  }
  if (workflow.contains('HEAD:refs/heads/main') ||
      workflow.contains('--force-with-lease origin HEAD~1:refs/heads/main')) {
    throw StateError('origin/main still lets release-cut.yml write main.');
  }
}

Future<void> _verifyDryRun(String repository, int runId) async {
  final run = _jsonObject(
    jsonDecode(await _ghApi('repos/$repository/actions/runs/$runId')),
    'workflow run',
  );
  final title = run['display_title'];
  if (run['event'] != 'workflow_dispatch' ||
      run['conclusion'] != 'success' ||
      run['head_branch'] != 'main' ||
      title is! String ||
      !title.contains('dry_run=true')) {
    throw StateError(
      'Run $runId is not a successful Cut Release dry run on main.',
    );
  }
}

Future<void> _verifyEffectiveRules(String repository, String branch) async {
  final rules = _jsonList(
    jsonDecode(await _ghApi('repos/$repository/rules/branches/$branch')),
    'effective rules',
  );
  final types = rules.map((rule) => rule['type']).toSet();
  const expected = {
    'deletion',
    'non_fast_forward',
    'pull_request',
    'required_status_checks',
  };
  if (!types.containsAll(expected)) {
    throw StateError('The effective $branch rules are incomplete: $types');
  }
}

bool _sameManagedRuleset(
  Map<String, dynamic> current,
  Map<String, Object> desired,
) {
  final managed = {
    for (final key in [
      'name',
      'target',
      'enforcement',
      'bypass_actors',
      'conditions',
      'rules',
    ])
      key: current[key],
  };
  return jsonEncode(_canonicalize(managed)) ==
      jsonEncode(_canonicalize(desired));
}

Object? _canonicalize(Object? value) {
  if (value is Map) {
    final keys = value.keys.map((key) => key.toString()).toList()..sort();
    return {for (final key in keys) key: _canonicalize(value[key])};
  }
  if (value is List) return value.map(_canonicalize).toList();
  return value;
}

int _appId(String response, String slug) {
  final app = _jsonObject(jsonDecode(response), slug);
  if (app['slug'] != slug || app['id'] is! int) {
    throw StateError('Could not resolve the $slug GitHub App.');
  }
  return app['id'] as int;
}

Future<String> _ghApi(
  String endpoint, {
  String method = 'GET',
  Map<String, Object>? body,
}) async {
  final process = await Process.start('gh', [
    'api',
    '--method',
    method,
    '-H',
    'X-GitHub-Api-Version: 2022-11-28',
    if (body != null) ...['--input', '-'],
    endpoint,
  ]);
  if (body != null) {
    process.stdin.write(jsonEncode(body));
  }
  await process.stdin.close();
  final stdoutText = await utf8.decoder.bind(process.stdout).join();
  final stderrText = await utf8.decoder.bind(process.stderr).join();
  final exitCode = await process.exitCode;
  if (exitCode != 0) {
    throw ProcessException('gh', ['api', endpoint], stderrText, exitCode);
  }
  return stdoutText;
}

final class const _Options({
  required final String repository,
  required final int dryRunRunId,
  required final bool apply,
}) {
  factory parse(List<String> arguments) {
    var apply = false;
    final values = <String, String>{};
    for (var index = 0; index < arguments.length; index++) {
      final argument = arguments[index];
      if (argument == '--apply') {
        apply = true;
        continue;
      }
      if (!argument.startsWith('--') || index + 1 >= arguments.length) {
        throw ArgumentError('Invalid argument: $argument');
      }
      values[argument.substring(2)] = arguments[++index];
    }
    final repository = values['repository'];
    final runId = int.tryParse(values['dry-run-run-id'] ?? '');
    if (repository == null ||
        !RegExp(r'^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$').hasMatch(repository) ||
        runId == null ||
        runId < 1) {
      throw ArgumentError(
        '--repository OWNER/REPO and --dry-run-run-id ID are required.',
      );
    }
    return _Options(repository: repository, dryRunRunId: runId, apply: apply);
  }
}

Map<String, dynamic> _jsonObject(Object? value, String name) {
  if (value is! Map<String, dynamic>) {
    throw FormatException('$name must be an object.');
  }
  return value;
}

List<Map<String, dynamic>> _jsonList(Object? value, String name) {
  if (value is! List) throw FormatException('$name must be a list.');
  return value.map((item) => _jsonObject(item, name)).toList();
}
