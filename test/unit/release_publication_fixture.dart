import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';

import '../../tool/release/resolve_publication.dart';

const releaseCommit = '1111111111111111111111111111111111111111';
const otherCommit = '2222222222222222222222222222222222222222';
const _platforms = <String>['linux', 'macos', 'windows'];

/// The files one publish run prepares, and what GitHub and the update bucket
/// already hold. Nothing here reaches the network.
class ReleasePublicationFixture({final String version = '1.2.0'}) {
  final Directory root = Directory.systemTemp.createTempSync(
    'alera-publication-',
  );
  final List<String> commands = <String>[];

  String? tagCommit;
  bool annotatedTag = true;

  /// Null stands for a 404, which GitHub also answers for a draft.
  Map<String, Object?>? release;
  String publishedRuntimeArchive = '';
  final Map<String, String> bucket = <String, String>{};

  /// Command prefixes that fail as an unreachable service does.
  final Set<String> failing = <String>{};

  String get indexKey => 'updates/stable/app-archive.json';
  String descriptorKey(String platform) =>
      'updates/stable/releases/$version/$platform/release.json';

  void prepareRun() {
    _write('release-assets/alera-$version-linux.deb', 'deb');
    _write('release-assets/alera-$version-windows.zip', 'zip');
    _write('mobile-release-assets/alera-$version-android.apk', 'apk');
    _write('public/$indexKey', index(version));
    for (final platform in _platforms) {
      _write('public/${descriptorKey(platform)}', 'descriptor $platform');
    }
    _write('public/runtime-archive.json', runtimeArchive('2026-12-25'));
  }

  /// What the first attempt leaves when it fails right after publishing.
  void publishRelease() {
    tagCommit = releaseCommit;
    publishedRuntimeArchive = runtimeArchive('2026-12-24');
    release = <String, Object?>{
      'draft': false,
      'assets': <Object?>[
        for (final path in <String>[
          'release-assets/alera-$version-linux.deb',
          'release-assets/alera-$version-windows.zip',
          'mobile-release-assets/alera-$version-android.apk',
          'public/$indexKey',
          'public/runtime-archive.json',
        ])
          <String, Object?>{
            'name': path.split('/').last,
            'state': 'uploaded',
            'digest':
                'sha256:${sha256.convert(File('${root.path}/$path').readAsBytesSync())}',
          },
      ],
    };
  }

  Map<String, Object?> asset(String name) =>
      (release!['assets']! as List<Object?>)
          .cast<Map<String, Object?>>()
          .singleWhere((asset) => asset['name'] == name);

  String index(String version, {String build = '1'}) =>
      jsonEncode(<String, Object?>{
        'schemaVersion': 3,
        'items': <Object?>[
          for (final platform in _platforms)
            <String, Object?>{
              'platform': platform,
              'version': version,
              'buildNumber': build,
            },
        ],
      });

  String runtimeArchive(String day, {String digest = 'aa'}) =>
      jsonEncode(<String, Object?>{
        'version': version,
        'publishedAt': '${day}T00:00:00Z',
        'items': <Object?>[
          <String, Object?>{'sha256': digest},
        ],
        'signature': 'signed on $day',
      });

  Future<String> resolveDesktop() => _resolve(
    'release-assets',
    DesktopPublication(
      version: version,
      channel: 'stable',
      publicRoot: '${root.path}/public',
      runtimeArchive: 'runtime-archive.json',
      bucket: 'updates-bucket',
      endpoint: 'https://bucket.example.test',
    ),
  );

  Future<String> resolveMobile() => _resolve('mobile-release-assets', null);

  Future<String> _resolve(String assets, DesktopPublication? desktop) =>
      resolvePublication(
        PublicationOptions(
          repository: 'owner/repository',
          tag: 'v$version',
          commit: releaseCommit,
          assetsDirectory: '${root.path}/$assets',
          desktop: desktop,
        ),
        _run,
      );

  Future<ProcessResult> _run(String executable, List<String> arguments) async {
    final command = '$executable ${arguments.join(' ')}';
    commands.add(command);
    if (failing.any(command.startsWith)) {
      return ProcessResult(0, 1, '', 'HTTP 502');
    }
    return switch ((executable, arguments)) {
      ('git', ['ls-remote', ...]) => _ok(_tagLines()),
      ('gh', ['api', ...]) =>
        release == null
            ? ProcessResult(0, 1, '', 'gh: Not Found (HTTP 404)')
            : _ok(jsonEncode(release)),
      ('gh', ['release', 'download', ...]) => _ok(publishedRuntimeArchive),
      ('aws', ['s3', 'cp', final source, '-', ...]) => _object(source),
      ('sha256sum', ['--', final file]) => _ok(
        '${sha256.convert(File(file).readAsBytesSync())}  $file\n',
      ),
      _ => throw StateError('Unexpected command: $command'),
    };
  }

  String _tagLines() => switch (tagCommit) {
    null => '',
    final commit when annotatedTag =>
      '3333333333333333333333333333333333333333\trefs/tags/v$version\n'
          '$commit\trefs/tags/v$version^{}\n',
    final commit => '$commit\trefs/tags/v$version\n',
  };

  ProcessResult _object(String source) {
    final object = bucket[source.replaceFirst('s3://updates-bucket/', '')];
    return object == null
        ? ProcessResult(
            0,
            1,
            '',
            'fatal error: An error occurred (404) when calling the HeadObject '
                'operation: Key does not exist',
          )
        : _ok(object);
  }

  ProcessResult _ok(String output) => ProcessResult(0, 0, output, '');

  void _write(String path, String content) => File('${root.path}/$path')
    ..createSync(recursive: true)
    ..writeAsStringSync(content);
}
