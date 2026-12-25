import 'package:alera/src/shared/infra/logging/log_redaction.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  setUp(resetRegisteredLogSecrets);
  tearDown(resetRegisteredLogSecrets);

  group('redactLogText', () {
    test('masks keyed secrets regardless of separator or quoting', () {
      final redacted = redactLogText(
        'connecting token=abc123def456 and "secret": "hunter2hunter"',
      );

      expect(redacted, isNot(contains('abc123def456')));
      expect(redacted, isNot(contains('hunter2hunter')));
      expect(redacted, contains(kRedactedPlaceholder));
    });

    test('masks the whole credential of an authorization header', () {
      for (final header in <String>[
        'Authorization: Bearer abc.def.ghi',
        'authorization=Basic abc.def.ghi',
        'Authorization: token abc.def.ghi',
        'Proxy-Authorization: Bearer abc.def.ghi',
        'Authorization: abc.def.ghi',
        '{"authorization":"Bearer abc.def.ghi","host":"example.com"}',
        r'{\"authorization\":\"Basic abc.def.ghi\"}',
      ]) {
        final redacted = redactLogText('request failed ($header)');

        expect(redacted, isNot(contains('abc.def.ghi')), reason: header);
        expect(redacted, contains(kRedactedPlaceholder), reason: header);
      }
      expect(
        redactLogText('{"authorization":"Bearer x.y","host":"example.com"}'),
        contains('example.com'),
      );
    });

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

    test('masks bearer headers', () {
      final redacted = redactLogText(
        'sent Bearer eyJhbGciOiJIUzI1NiJ9.payload upstream',
      );

      expect(redacted, isNot(contains('eyJhbGciOiJIUzI1NiJ9.payload')));
      expect(redacted, contains('Bearer $kRedactedPlaceholder'));
    });

    test('masks a registered literal with no key beside it', () {
      registerLogSecret('s3cret-control-token-value');

      final redacted = redactLogText(
        'client presented s3cret-control-token-value while attaching',
      );

      expect(redacted, isNot(contains('s3cret-control-token-value')));
      expect(redacted, contains(kRedactedPlaceholder));
    });

    test('ignores registered values too short to be distinctive', () {
      registerLogSecret('abc');

      expect(redactLogText('abc def'), 'abc def');
    });

    test('leaves ordinary diagnostic text untouched', () {
      const message = 'failed to open workspace ws-17: database is locked';

      expect(redactLogText(message), message);
    });

    test('omits oversized input before running redaction patterns', () {
      registerLogSecret('oversized-redaction-secret');
      final input = '${'x' * (8 * 1024 + 1)} oversized-redaction-secret';

      expect(redactLogText(input), '[oversized log field omitted]');
    });

    test('masks a device token reported by the mobile transport', () {
      final redacted = redactLogText(
        '{"deviceToken":"kQ8f2mZp01xTuv","deviceId":"phone-1"}',
      );

      expect(redacted, isNot(contains('kQ8f2mZp01xTuv')));
      expect(redacted, contains('phone-1'));
    });
  });
}
