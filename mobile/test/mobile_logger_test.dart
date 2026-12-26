import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/core/logging/log_redaction.dart';
import 'package:alera_mobile/src/core/logging/mobile_logger.dart';
import 'package:alera_mobile/src/core/logging/rotating_log_sink.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:logging/logging.dart';

void main() {
  late Directory root;

  setUp(() async {
    root = Directory.systemTemp.createTempSync('alera-mobile-logger');
    await MobileLogger.resetForTesting();
    resetRegisteredLogSecrets();
  });

  tearDown(() async {
    await MobileLogger.resetForTesting();
    resetRegisteredLogSecrets();
    if (root.existsSync()) {
      root.deleteSync(recursive: true);
    }
  });

  Future<List<Map<String, Object?>>> readRecords() async {
    await MobileLogger.flush();
    return MobileLogger.sink!
        .fileFor(0)
        .readAsLinesSync()
        .where((line) => line.trim().isNotEmpty)
        .map((line) => jsonDecode(line) as Map<String, Object?>)
        .toList();
  }

  group('MobileLogger', () {
    test('writes records tagged as coming from mobile', () async {
      await MobileLogger.configure(directory: root);

      Logger('HostList').info('loaded paired hosts');

      final records = await readRecords();
      expect(records.single['source'], 'mobile');
      expect(records.single['msg'], 'loaded paired hosts');
      expect(records.single['logger'], 'HostList');
    });

    test('keeps the error and stack trace', () async {
      await MobileLogger.configure(directory: root);

      Logger('MobileRuntimeClient').warning(
        'runtime connection failed',
        StateError('socket closed'),
        .fromString('#0 fakeFrame'),
      );

      final records = await readRecords();
      expect(records.single['error'], contains('socket closed'));
      expect(records.single['stack'], contains('fakeFrame'));
    });

    test('never writes a registered device token', () async {
      await MobileLogger.configure(directory: root);
      registerLogSecret('device-token-abcdef123456');

      Logger('MobileRuntimeClient')
          .info('authenticated with device-token-abcdef123456');

      await MobileLogger.flush();
      final contents = MobileLogger.sink!.fileFor(0).readAsStringSync();
      expect(contents, isNot(contains('device-token-abcdef123456')));
      expect(contents, contains(kRedactedPlaceholder));
    });

    test('records an error that reached a global handler', () async {
      await MobileLogger.configure(directory: root);

      MobileLogger.recordError(
        StateError('boom'),
        .fromString('#0 zoneFrame'),
        context: 'Zone',
      );

      final records = await readRecords();
      expect(records.single['level'], 'SEVERE');
      expect(records.single['logger'], 'Zone');
    });

    test('logFiles lists what an export would attach', () async {
      await MobileLogger.configure(directory: root);

      Logger('HostList').info('one');
      await MobileLogger.flush();

      expect(MobileLogger.logFiles(), hasLength(1));
    });
  });

  group('mobile rotation defaults', () {
    test('are smaller than the desktop caps', () {
      expect(kDefaultLogMaxBytes, 2 * 1024 * 1024);
      expect(kDefaultLogMaxFiles, 3);
    });

    test('rotate and drop the oldest file', () async {
      final sink = RotatingLogSink(
        directory: root,
        baseName: 'alera-mobile',
        maxBytes: 100,
        maxFiles: 3,
      );

      for (var index = 0; index < 6; index++) {
        await sink.writeLine('x' * 79);
      }
      await sink.close();

      expect(sink.fileFor(2).existsSync(), isTrue);
      expect(sink.fileFor(3).existsSync(), isFalse);
    });
  });

  group('redaction', () {
    test('masks every part of an authorization header', () {
      for (final header in <String>[
        'Authorization: Digest username="Mufasa", realm="r", response="s3cret"',
        'Authorization: Digest username=Mufasa,response=s3cret, qop=auth',
        r'{"authorization":"Digest username=\"Mufasa\", response=\"s3cret\"","host":"example.com"}',
        r'{\"authorization\":\"Digest username=\\\"Mufasa\\\", response=\\\"s3cret\\\"\",\"host\":\"example.com\"}',
        'Authorization: AWS4-HMAC-SHA256 Credential=Mufasa/s3/aws4_request, '
            'SignedHeaders=host;x-amz-date, Signature=s3cret',
        "{'Authorization': 'Basic s3cret', 'host': 'example.com'}",
        "{'Authorization': 'Digest username=\"Mufasa\", response=\"s3cret\"', 'host': 'example.com'}",
        "curl -H 'Authorization: Bearer s3cret' https://example.com",
        '{Authorization: Bearer s3cret, host: example.com}',
        'Authorization: Digest username="Mufasa", response="s3cret cut',
        '{authorization: [Basic s3cret], host: [example.com]}',
        '{"authorization":["Basic s3cret"],"host":"example.com"}',
        r'curl -H "Authorization: Digest username=\"Mufasa\", response=\"s3cret\"" https://example.com',
        'Authorization: Digest username="Mufasa",\r\n response="s3cret"\r\nHost: example.com',
        'Authorization: token s3cret',
        'Authorization: Negotiate s3cret==',
        r'Authorization: Basic Mufasa\s3cret',
        'authorization: retry password: s3cret, host=example.com',
      ]) {
        final redacted = redactLogText(header);

        expect(redacted, isNot(contains('s3cret')), reason: header);
        expect(redacted, isNot(contains('Mufasa')), reason: header);
        expect(redacted, contains(kRedactedPlaceholder), reason: header);
        expect(
          redacted.contains('example.com'),
          header.contains('example.com'),
          reason: header,
        );
      }
      const plain = 'authorization failed for example.com, retry=3';
      expect(redactLogText(plain), plain);
      expect(
        redactLogText('authorization: pending retry=3, host=example.com'),
        contains('host=example.com'),
      );
    });

    test('masks a field full of backslashes without delay', () {
      final clock = Stopwatch()..start();
      redactLogText(r'authorization: \"' + r'\' * 8000);
      expect(clock.elapsed, lessThan(const Duration(milliseconds: 100)));
    });

    test('masks the whole credential of an authorization header', () {
      for (final header in <String>[
        'Authorization: Bearer abc.def.ghi',
        '{"authorization":"Basic abc.def.ghi"}',
      ]) {
        expect(redactLogText(header), isNot(contains('abc.def.ghi')));
      }
    });

    test('masks keyed secrets and bearer headers', () {
      final redacted = redactLogText(
        'deviceToken=abc123def456 and Bearer eyJhbGciOi.payload',
      );

      expect(redacted, isNot(contains('abc123def456')));
      expect(redacted, isNot(contains('eyJhbGciOi.payload')));
    });
  });
}
