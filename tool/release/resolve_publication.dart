import 'dart:convert';
import 'dart:io';

/// Decides how the publish job handles one product of a release.
///
/// Prints `publish` when nothing of [PublicationOptions.tag] is public yet, and `resume`
/// when an earlier attempt of the same job made this exact release public and
/// only the steps after it are missing. Anything else fails, so a re-run never
/// replaces what users can already download.
///
/// Imports only `dart:` libraries: the job runs it without a pub resolution
/// when it publishes the mobile app alone.
Future<void> main(List<String> args) async {
  try {
    stdout.writeln(await resolvePublication(_Options.parse(args), _run));
  } on PublicationException catch (error) {
    stderr.writeln('::error::${error.message}');
    exitCode = 1;
  } on FormatException catch (error) {
    stderr.writeln('::error::${error.message}');
    exitCode = 64;
  }
}

typedef CommandRunner = Future<ProcessResult> Function(
  String executable,
  List<String> arguments,
);

Future<ProcessResult> _run(String executable, List<String> arguments) =>
    Process.run(
      executable,
      arguments,
      stdoutEncoding: utf8,
      stderrEncoding: utf8,
    );

class const PublicationException(final String message) implements Exception {
  @override
  String toString() => message;
}

/// The desktop files outside `release-assets` and the R2 channel they feed.
class const DesktopPublication({
  required final String version,
  required final String channel,

  /// Local folder with the same layout as the bucket.
  required final String publicRoot,
  required final String runtimeArchive,
  required final String bucket,
  required final String endpoint,
}) {
  String get indexKey => 'updates/$channel/app-archive.json';
}

Future<String> resolvePublication(
  PublicationOptions options,
  CommandRunner run,
) async {
  final tag = options.tag;
  final tagCommit = await _tagCommit(options, run);
  if (tagCommit != null && tagCommit != options.commit) {
    throw PublicationException(
      'Tag $tag points at $tagCommit, not at this release (${options.commit}).',
    );
  }
  final release = await _publicRelease(options, run);
  if (release == null) {
    return 'publish';
  }
  if (tagCommit == null) {
    throw PublicationException(
      'Release $tag is public, but its tag does not exist.',
    );
  }

  final published = _assetDigests(release, tag);
  final files = <String>[
    ..._filesIn(options.assetsDirectory),
    if (options.desktop case final desktop?)
      '${desktop.publicRoot}/${desktop.indexKey}',
  ];
  for (final file in files) {
    final name = file.split('/').last;
    if (!published.containsKey(name)) {
      throw PublicationException('Release $tag is public without $name.');
    }
    final digest = published[name];
    if (digest == null) {
      throw PublicationException(
        'GitHub reports no usable SHA-256 for $name in release $tag.',
      );
    }
    if (digest != await _sha256(file, run)) {
      throw PublicationException(
        'The published $name of release $tag is not the file of this run.',
      );
    }
  }
  if (options.desktop case final desktop?) {
    await _checkRuntimeArchive(options, desktop, run);
    await _checkUpdateChannel(desktop, run);
  }
  return 'resume';
}

Future<String?> _tagCommit(
  PublicationOptions options,
  CommandRunner run,
) async {
  final ref = 'refs/tags/${options.tag}';
  final result = await run('git', <String>[
    'ls-remote',
    '--tags',
    'origin',
    ref,
    '$ref^{}',
  ]);
  if (result.exitCode != 0) {
    throw PublicationException(
      'Could not read tag ${options.tag}: ${_output(result)}',
    );
  }
  final refs = <String, String>{
    for (final line in const LineSplitter().convert('${result.stdout}'))
      if (line.split('\t') case [final commit, final name]) name: commit,
  };
  // The peeled entry is the commit behind an annotated tag.
  return refs['$ref^{}'] ?? refs[ref];
}

/// The public release, or null when it does not exist or is still a draft.
Future<Map<String, Object?>?> _publicRelease(
  PublicationOptions options,
  CommandRunner run,
) async {
  // This endpoint answers 404 for a draft, which has no public tag page.
  final result = await run('gh', <String>[
    'api',
    'repos/${options.repository}/releases/tags/${options.tag}',
  ]);
  if (result.exitCode != 0) {
    if ('${result.stderr}'.contains('(HTTP 404)')) {
      return null;
    }
    throw PublicationException(
      'Could not read release ${options.tag}: ${_output(result)}',
    );
  }
  final release = _jsonObject('${result.stdout}', 'release ${options.tag}');
  return switch (release['draft']) {
    false => release,
    true => null,
    _ => throw PublicationException(
      'GitHub did not say whether release ${options.tag} is a draft.',
    ),
  };
}

/// Every asset by name, with a null digest when it cannot be compared.
Map<String, String?> _assetDigests(Map<String, Object?> release, String tag) {
  final assets = release['assets'];
  if (assets is! List<Object?>) {
    throw PublicationException('Release $tag has no readable asset list.');
  }
  final digests = <String, String?>{};
  for (final asset in assets) {
    if (asset case {'name': final String name}) {
      final digest = asset['state'] == 'uploaded' ? asset['digest'] : null;
      digests[name] = digest is String
          ? RegExp(r'^sha256:([0-9a-f]{64})$').firstMatch(digest)?.group(1)
          : null;
    }
  }
  return digests;
}

List<String> _filesIn(String directory) {
  final files = <String>[
    for (final entity in Directory(directory).listSync())
      if (entity is File) entity.path.replaceAll(r'\', '/'),
  ]..sort();
  if (files.isEmpty) {
    throw PublicationException('$directory has no files to compare.');
  }
  return files;
}

/// The runtime archive carries the day it was built and a signature over it,
/// so a re-run on another day differs there and only there.
Future<void> _checkRuntimeArchive(
  PublicationOptions options,
  DesktopPublication desktop,
  CommandRunner run,
) async {
  final name = desktop.runtimeArchive;
  final result = await run('gh', <String>[
    'release',
    'download',
    options.tag,
    '--repo',
    options.repository,
    '--pattern',
    name,
    '--output',
    '-',
  ]);
  if (result.exitCode != 0) {
    throw PublicationException(
      'Could not read the published $name: ${_output(result)}',
    );
  }
  String comparable(String source, String label) {
    final archive = _jsonObject(source, label)
      ..remove('publishedAt')
      ..remove('signature');
    return jsonEncode(_sorted(archive));
  }

  final local = File('${desktop.publicRoot}/$name').readAsStringSync();
  if (comparable('${result.stdout}', 'the published $name') !=
      comparable(local, name)) {
    throw PublicationException(
      'The published $name of release ${options.tag} is not the file of this '
      'run.',
    );
  }
}

Future<void> _checkUpdateChannel(
  DesktopPublication desktop,
  CommandRunner run,
) async {
  final index = await _bucketObject(desktop, desktop.indexKey, run);
  // A channel without an index offers nothing yet, so nothing can go backwards.
  if (index != null) {
    final items = _jsonObject(index, 'the live update index')['items'];
    if (items is! List<Object?> || items.isEmpty) {
      throw const PublicationException('The live update index has no items.');
    }
    final current = ReleaseVersion.parse(desktop.version);
    var sameVersion = false;
    for (final item in items) {
      final version = item is Map ? item['version'] : null;
      if (version is! String) {
        throw const PublicationException(
          'The live update index has an item without a version.',
        );
      }
      final order = ReleaseVersion.parse(version).compareTo(current);
      if (order > 0) {
        throw PublicationException(
          'The ${desktop.channel} channel already offers $version, which is '
          'newer than ${desktop.version}.',
        );
      }
      sameVersion = sameVersion || order == 0;
    }
    if (sameVersion &&
        index != _localObject(desktop, desktop.indexKey).readAsStringSync()) {
      throw PublicationException(
        'The ${desktop.channel} channel already offers another build of '
        '${desktop.version}.',
      );
    }
  }

  // An upload that stopped halfway may have left descriptors behind.
  final prefix = 'updates/${desktop.channel}/releases/${desktop.version}';
  for (final platform in const <String>['linux', 'macos', 'windows']) {
    final key = '$prefix/$platform/release.json';
    final local = _localObject(desktop, key).readAsStringSync();
    final live = await _bucketObject(desktop, key, run);
    if (live != null && live != local) {
      throw PublicationException('The live $key is not the file of this run.');
    }
  }
}

File _localObject(DesktopPublication desktop, String key) =>
    File('${desktop.publicRoot}/$key');

/// The object text, or null only when the bucket says it does not exist.
Future<String?> _bucketObject(
  DesktopPublication desktop,
  String key,
  CommandRunner run,
) async {
  final result = await run('aws', <String>[
    's3',
    'cp',
    's3://${desktop.bucket}/$key',
    '-',
    '--endpoint-url',
    desktop.endpoint,
  ]);
  if (result.exitCode == 0) {
    return '${result.stdout}';
  }
  if ('${result.stderr}'.contains('(404)')) {
    return null;
  }
  throw PublicationException(
    'Could not read the live $key: ${_output(result)}',
  );
}

Future<String> _sha256(String file, CommandRunner run) async {
  final result = await run('sha256sum', <String>['--', file]);
  final digest = RegExp(r'^\\?([0-9a-f]{64}) ').firstMatch('${result.stdout}');
  if (result.exitCode != 0 || digest == null) {
    throw PublicationException('Could not hash $file: ${_output(result)}');
  }
  return digest.group(1)!;
}

Map<String, Object?> _jsonObject(String source, String label) {
  try {
    if (jsonDecode(source) case final Map<String, Object?> value) {
      return value;
    }
  } on FormatException {
    // Reported below without the content, which can be an error page.
  }
  throw PublicationException('Could not read $label as a JSON object.');
}

Object? _sorted(Object? value) => switch (value) {
  final Map<String, Object?> map => <String, Object?>{
    for (final key in map.keys.toList()..sort()) key: _sorted(map[key]),
  },
  final List<Object?> list => list.map(_sorted).toList(),
  _ => value,
};

String _output(ProcessResult result) {
  final error = '${result.stderr}'.trim();
  return error.isEmpty ? 'exit code ${result.exitCode}' : error;
}

/// `X.Y.Z` or `X.Y.Z-rc.N`; a candidate comes before its stable version.
class const ReleaseVersion._(final List<int> _parts)
    implements Comparable<ReleaseVersion> {
  factory parse(String value) {
    final match = RegExp(r'^(\d+)\.(\d+)\.(\d+)(?:-rc\.(\d+))?$')
        .firstMatch(value);
    if (match == null) {
      throw PublicationException('Unsupported release version $value.');
    }
    return ReleaseVersion._(<int>[
      for (var group = 1; group <= 3; group += 1)
        int.parse(match.group(group)!),
      match.group(4) == null ? 1 : 0,
      int.parse(match.group(4) ?? '0'),
    ]);
  }

  @override
  int compareTo(ReleaseVersion other) {
    for (var index = 0; index < _parts.length; index += 1) {
      final order = _parts[index].compareTo(other._parts[index]);
      if (order != 0) {
        return order;
      }
    }
    return 0;
  }
}

class const PublicationOptions({
  required final String repository,
  required final String tag,
  required final String commit,
  required final String assetsDirectory,
  final DesktopPublication? desktop,
});

abstract final class _Options {
  static PublicationOptions parse(List<String> args) {
    final values = <String, String>{};
    for (var index = 0; index < args.length; index += 2) {
      if (!args[index].startsWith('--') || index + 1 >= args.length) {
        throw FormatException('Unexpected argument ${args[index]}.');
      }
      values[args[index].substring(2)] = args[index + 1];
    }
    String required(String name) {
      final value = values.remove(name);
      if (value == null || value.isEmpty) {
        throw FormatException('--$name is required.');
      }
      return value;
    }

    final options = PublicationOptions(
      repository: required('repository'),
      tag: required('tag'),
      commit: required('commit'),
      assetsDirectory: required('assets'),
      desktop: values.isEmpty
          ? null
          : DesktopPublication(
              version: required('version'),
              channel: required('channel'),
              publicRoot: required('public'),
              runtimeArchive: required('runtime-archive'),
              bucket: required('bucket'),
              endpoint: required('endpoint'),
            ),
    );
    if (values.isNotEmpty) {
      throw FormatException('Unknown option --${values.keys.first}.');
    }
    return options;
  }
}
