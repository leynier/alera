import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:yaml/yaml.dart';

import '../../tool/release/resolve_publication.dart';
import 'release_publication_fixture.dart';

void main() {
  late ReleasePublicationFixture fixture;

  setUp(() => fixture = ReleasePublicationFixture()..prepareRun());
  tearDown(() => fixture.root.deleteSync(recursive: true));

  Matcher stopsWith(String message) => throwsA(
    isA<PublicationException>().having(
      (error) => error.message,
      'message',
      contains(message),
    ),
  );

  group('a first run', () {
    test('publishes when neither the tag nor the release exists', () async {
      expect(await fixture.resolveDesktop(), 'publish');
      expect(await fixture.resolveMobile(), 'publish');
      expect(fixture.commands, isNot(contains(startsWith('aws'))));
    });

    test('publishes again over a draft with a half finished upload', () async {
      fixture.tagCommit = releaseCommit;
      expect(await fixture.resolveDesktop(), 'publish');
      fixture.release = <String, Object?>{'draft': true};
      expect(await fixture.resolveDesktop(), 'publish');
    });
  });

  group('a re-run after the release became public', () {
    setUp(() => fixture.publishRelease());

    test('resumes when the update upload failed', () async {
      fixture.bucket[fixture.indexKey] = fixture.index('1.1.9');

      expect(await fixture.resolveDesktop(), 'resume');
      expect(await fixture.resolveMobile(), 'resume');
    });

    test('resumes in a channel that never had an upload', () async {
      expect(await fixture.resolveDesktop(), 'resume');
    });

    test('resumes a half finished update upload', () async {
      fixture.bucket[fixture.indexKey] = fixture.index('1.1.9');
      final linux = fixture.descriptorKey('linux');
      fixture.bucket[linux] = 'descriptor linux';
      expect(await fixture.resolveDesktop(), 'resume');

      fixture.bucket[fixture.indexKey] = fixture.index('1.2.0');
      expect(await fixture.resolveDesktop(), 'resume');
    });

    test('accepts a lightweight tag', () async {
      fixture.annotatedTag = false;
      expect(await fixture.resolveMobile(), 'resume');
    });

    test('stops when the bucket holds another build of the version', () async {
      final linux = fixture.descriptorKey('linux');
      fixture.bucket[linux] = 'descriptor of another build';
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('The live $linux is not the file of this run'),
      );

      fixture.bucket
        ..remove(linux)
        ..[fixture.indexKey] = fixture.index('1.2.0', build: '2');
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('already offers another build of 1.2.0'),
      );
    });

    test('stops when the channel already offers a newer version', () async {
      for (final newer in <String>['1.2.1', '1.10.0', '2.0.0-rc.1']) {
        fixture.bucket[fixture.indexKey] = fixture.index(newer);
        await expectLater(
          fixture.resolveDesktop(),
          stopsWith('already offers $newer'),
        );
      }
    });

    test('stops when a published file has other content', () async {
      fixture.asset('alera-1.2.0-linux.deb')['digest'] = 'sha256:${'0' * 64}';
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('The published alera-1.2.0-linux.deb'),
      );

      fixture
        ..publishRelease()
        ..asset('app-archive.json')['digest'] = 'sha256:${'0' * 64}';
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('The published app-archive.json'),
      );
    });

    test('stops when a published file is missing or unreadable', () async {
      (fixture.release!['assets']! as List<Object?>).removeWhere(
        (asset) => (asset! as Map)['name'] == 'app-archive.json',
      );
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('public without app-archive.json'),
      );

      for (final (field, value) in <(String, Object?)>[
        ('digest', null),
        ('digest', 'sha512:abc'),
        ('state', 'starter'),
      ]) {
        fixture
          ..publishRelease()
          ..asset('app-archive.json')[field] = value;
        await expectLater(
          fixture.resolveDesktop(),
          stopsWith('no usable SHA-256 for app-archive.json'),
        );
      }

      fixture.release = <String, Object?>{'draft': false};
      await expectLater(fixture.resolveDesktop(), stopsWith('asset list'));
    });

    test('compares the runtime archive without its build day', () async {
      expect(await fixture.resolveDesktop(), 'resume');

      fixture.publishedRuntimeArchive = fixture.runtimeArchive(
        '2026-12-24',
        digest: 'bb',
      );
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('The published runtime-archive.json'),
      );

      fixture.publishedRuntimeArchive = '<html>';
      await expectLater(fixture.resolveDesktop(), stopsWith('JSON object'));
    });

    test('stops when a live index cannot be understood', () async {
      for (final index in <String>[
        '<html>',
        '{"items":[]}',
        '{"items":[{}]}',
        '{"items":[{"version":"latest"}]}',
      ]) {
        fixture.bucket[fixture.indexKey] = index;
        await expectLater(
          fixture.resolveDesktop(),
          throwsA(isA<PublicationException>()),
        );
      }
    });
  });

  test('stops when the tag points at another commit', () async {
    fixture.tagCommit = otherCommit;
    await expectLater(
      fixture.resolveDesktop(),
      stopsWith('points at $otherCommit'),
    );
    fixture
      ..publishRelease()
      ..tagCommit = otherCommit;
    await expectLater(
      fixture.resolveDesktop(),
      stopsWith('points at $otherCommit'),
    );
  });

  test('stops when a public release has no tag', () async {
    fixture
      ..publishRelease()
      ..tagCommit = null;
    await expectLater(fixture.resolveMobile(), stopsWith('does not exist'));
  });

  test('stops when a service does not answer', () async {
    fixture.publishRelease();
    for (final command in <String>[
      'git ls-remote',
      'gh api',
      'gh release download',
      'aws s3 cp',
      'sha256sum',
    ]) {
      fixture.failing
        ..clear()
        ..add(command);
      await expectLater(
        fixture.resolveDesktop(),
        stopsWith('HTTP 502'),
        reason: command,
      );
    }
  });

  test('orders candidates before their stable version', () {
    final versions =
        <String>['1.2.0', '1.2.0-rc.10', '1.2.0-rc.9', '1.10.0', '1.1.9']..sort(
          (left, right) =>
              ReleaseVersion.parse(left).compareTo(ReleaseVersion.parse(right)),
        );
    expect(versions, <String>[
      '1.1.9',
      '1.2.0-rc.9',
      '1.2.0-rc.10',
      '1.2.0',
      '1.10.0',
    ]);
  });

  group('the publish job', () {
    final jobs =
        (loadYaml(File('.github/workflows/release-cut.yml').readAsStringSync())
                as YamlMap)['jobs']
            as YamlMap;
    final publish = jobs['publish'] as YamlMap;
    final steps = <YamlMap>[
      for (final step in (publish['steps'] as YamlList).cast<YamlMap>())
        if (step['parallel'] case final YamlList parallel)
          ...parallel.cast<YamlMap>()
        else
          step,
    ];
    int indexOf(String name) =>
        steps.indexWhere((step) => step['name'] == name);
    final resolve = steps.singleWhere((step) => step['id'] == 'publication');

    test('decides before it writes anything', () {
      final decision = steps.indexOf(resolve);
      for (final name in <String>[
        'Push release tags',
        'Create draft desktop release',
        'Create draft mobile release',
        'Publish update archive to R2',
        'Cleanup old R2 desktop updates',
      ]) {
        expect(indexOf(name), greaterThan(decision), reason: name);
      }
    });

    test('changes a GitHub release only when it publishes', () {
      for (final (prefix, product) in <(String, String)>[
        ('desktop', 'desktop'),
        ('mobile', 'mobile'),
      ]) {
        for (final name in <String>[
          'Create draft $prefix release',
          'Upload $prefix release assets',
          'Attest $prefix release assets',
          'Publish $prefix release',
        ]) {
          expect(
            steps[indexOf(name)]['if'],
            "steps.publication.outputs.$product == 'publish'",
            reason: name,
          );
        }
      }
      expect(
        steps[indexOf('Publish update archive to R2')]['if'],
        "needs.plan.outputs.desktop_should_release == 'true'",
      );
    });

    test('counts a resumed release as public', () {
      final outputs = publish['outputs'] as YamlMap;
      for (final (output, product) in <(String, String)>[
        ('desktop_assets_public', 'desktop'),
        ('mobile_assets_public', 'mobile'),
        ('landing_assets_ready', 'desktop'),
        ('landing_assets_ready', 'mobile'),
      ]) {
        expect(
          outputs[output],
          contains("steps.publication.outputs.$product == 'resume'"),
          reason: output,
        );
      }
    });

    test('keeps the files a re-run needs for a week', () {
      final uploads = <YamlMap>[
        for (final job in jobs.values.cast<YamlMap>())
          for (final step in (job['steps'] as YamlList).cast<YamlMap>())
            for (final item in <YamlMap>[
              step,
              ...?(step['parallel'] as YamlList?)?.cast<YamlMap>(),
            ])
              if ('${item['uses']}'.startsWith('actions/upload-artifact@'))
                item['with'] as YamlMap,
      ];
      for (final name in <String>[
        r'updater-${{ matrix.platform }}',
        r'release-${{ matrix.platform }}',
        'release-runtime',
        'mobile-android-release-assets',
      ]) {
        final upload = uploads.singleWhere((upload) => upload['name'] == name);
        expect(upload['retention-days'], 7, reason: name);
      }
    });

    test('fails without a decision when the script stops', () {
      final bin = Directory('${fixture.root.path}/bin')..createSync();
      final output = File('${fixture.root.path}/output')..writeAsStringSync('');
      final dart = File('${bin.path}/dart');
      ProcessResult run(String body) {
        dart.writeAsStringSync('#!/usr/bin/env bash\n$body\n');
        Process.runSync('chmod', <String>['+x', dart.path]);
        return Process.runSync(
          'bash',
          <String>['-e', '-c', resolve['run'] as String],
          environment: <String, String>{
            'PATH': '${bin.path}:${Platform.environment['PATH'] ?? ''}',
            'GITHUB_OUTPUT': output.path,
            'GITHUB_STEP_SUMMARY': '${fixture.root.path}/summary',
            'GITHUB_REPOSITORY': 'owner/repository',
            'RELEASE_SHA': releaseCommit,
            'CHANNEL': 'stable',
            'DESKTOP_SHOULD_RELEASE': 'true',
            'DESKTOP_TAG': 'v1.2.0',
            'DESKTOP_VERSION': '1.2.0',
            'MOBILE_SHOULD_RELEASE': 'true',
            'MOBILE_TAG': 'v1.0.0-mobile',
            'ALERA_RUNTIME_ARCHIVE_FILE': 'runtime-archive.json',
            'ALERA_R2_BUCKET': 'updates-bucket',
            'R2_ENDPOINT': 'https://bucket.example.test',
          },
        );
      }

      expect(run('echo resume').exitCode, 0);
      expect(output.readAsLinesSync(), <String>[
        'desktop=resume',
        'mobile=resume',
      ]);

      output.writeAsStringSync('');
      expect(run('echo stop >&2; exit 1').exitCode, isNot(0));
      expect(output.readAsStringSync(), isEmpty);
    }, skip: Platform.isWindows ? 'The job runs on Linux' : false);
  });
}
