import 'package:alera_mobile/src/features/runtime/domain/mobile_source_control.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('stash pop sends the commit that the runtime listed', () {
    final stash = MobileGitStash.fromJson(const <String, Object?>{
      'index': 2,
      'message': 'wip',
      'oid': 'abc123',
    });
    final write = MobileGitWrite.stashPop(stash);

    expect(write.action.verb, 'mobile.git.stashPop');
    expect(write.payload('w'), {
      'workspaceId': 'w',
      'stashIndex': 2,
      'stashOid': 'abc123',
    });
  });

  test('stash pop sends only the place that an older runtime listed', () {
    final stash = MobileGitStash.fromJson(const <String, Object?>{'index': 2});

    expect(MobileGitWrite.stashPop(stash).payload('w'), {
      'workspaceId': 'w',
      'stashIndex': 2,
    });
  });
}
