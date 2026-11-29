import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

import 'agent_chat_contract_transport.dart';

const _chat = AgentChatRef(chatId: 'c', workspaceId: 'w');
const _authorize = 'https://auth.example/authorize?state=s';

AgentChatItem _notice(Map<String, Object?>? signIn) =>
    AgentChatItem.fromJson(<String, Object?>{
      'itemId': 'notice-1',
      'type': 'notice',
      'status': 'completed',
      'createdAt': '2026-11-29T00:00:00Z',
      'updatedAt': '2026-11-29T00:00:00Z',
      'title': 'MCP server docs failed to start.',
      if (signIn != null) 'data': <String, Object?>{'mcpSignIn': signIn},
    });

void main() {
  test('a notice reads the sign-in the runtime keeps in its data', () {
    final required = AgentChatMcpSignIn.fromItem(
      _notice(<String, Object?>{'server': 'docs', 'status': 'required'}),
    )!;
    expect(required.server, 'docs');
    expect(required.offersSignIn, isTrue);
    expect(required.statusLine, isNull);
    final failed = AgentChatMcpSignIn.fromItem(
      _notice(<String, Object?>{
        'server': 'docs',
        'status': 'failed',
        'error': 'denied',
      }),
    )!;
    expect(failed.offersSignIn, isTrue);
    expect(failed.statusLine, 'The sign-in to docs did not finish: denied');
    final signedIn = AgentChatMcpSignIn.fromItem(
      _notice(<String, Object?>{'server': 'docs', 'status': 'signedIn'}),
    )!;
    expect(signedIn.offersSignIn, isFalse);
    expect(AgentChatMcpSignIn.fromItem(_notice(null)), isNull);
  });

  group('startAgentChatMcpSignIn', () {
    late AgentChatContractTransport transport;
    late RuntimeAgentChatLifecycleRepository lifecycle;
    setUp(() {
      transport = AgentChatContractTransport();
      lifecycle = RuntimeAgentChatLifecycleRepository(transport);
    });

    test('asks the runtime and returns the page to approve on', () async {
      transport.capabilities.add(AgentChatWire.mcpSignInCapability);
      transport.responses[AgentChatWire.mcpSignIn] = <String, Object?>{
        'authorizationUrl': _authorize,
        'completesOnHost': false,
        'signedIn': false,
      };

      final outcome = await startAgentChatMcpSignIn(
        lifecycle: lifecycle,
        chat: _chat,
        requestId: 'r-1',
        server: 'docs',
      );

      expect(outcome.error, isNull);
      expect(outcome.start!.authorizationUrl, Uri.parse(_authorize));
      expect(outcome.start!.completesOnHost, isFalse);
      final (verb, payload) = transport.requests.single;
      expect(verb, AgentChatWire.mcpSignIn);
      expect(payload['server'], 'docs');
      expect(payload['requestId'], 'r-1');
    });

    test('never opens an address that is not a web page', () async {
      transport.capabilities.add(AgentChatWire.mcpSignInCapability);
      transport.responses[AgentChatWire.mcpSignIn] = <String, Object?>{
        'authorizationUrl': 'file:///etc/passwd',
      };

      final outcome = await startAgentChatMcpSignIn(
        lifecycle: lifecycle,
        chat: _chat,
        requestId: 'r-1',
        server: 'docs',
      );

      expect(outcome.start, isNull);
      expect(outcome.error, isNotEmpty);
    });

    test('a runtime without the verb fails without a request', () async {
      final outcome = await startAgentChatMcpSignIn(
        lifecycle: lifecycle,
        chat: _chat,
        requestId: 'r-1',
        server: 'docs',
      );

      expect(outcome.error, isNotEmpty);
      expect(transport.requests, isEmpty);
    });
  });

  group('finishAgentChatMcpSignIn', () {
    const callback = 'http://127.0.0.1:4567/callback?code=c&state=s';
    Future<AgentChatMcpSignInFinish> finish(
      AgentChatTransport transport, {
      String callbackUrl = callback,
    }) => finishAgentChatMcpSignIn(
      lifecycle: RuntimeAgentChatLifecycleRepository(transport),
      chat: _chat,
      requestId: 'r-2',
      server: 'docs',
      callbackUrl: callbackUrl,
    );

    test('hands the pasted address to the runtime', () async {
      final transport = AgentChatContractTransport()
        ..capabilities.add(AgentChatWire.mcpSignInCompleteCapability)
        ..responses[AgentChatWire.mcpSignInComplete] = <String, Object?>{
          'signedIn': true,
        };

      final outcome = await finish(transport, callbackUrl: '  $callback ');

      expect(outcome.status, AgentChatMcpSignInFinishStatus.signedIn);
      final (verb, payload) = transport.requests.single;
      expect(verb, AgentChatWire.mcpSignInComplete);
      expect(payload['callbackUrl'], callback);
      expect(payload['server'], 'docs');
      expect(payload['chatId'], 'c');
    });

    test('a blank paste never reaches the runtime', () async {
      final transport = AgentChatContractTransport()
        ..capabilities.add(AgentChatWire.mcpSignInCompleteCapability);

      final outcome = await finish(transport, callbackUrl: '   ');

      expect(outcome.status, AgentChatMcpSignInFinishStatus.retry);
      expect(transport.requests, isEmpty);
    });

    test('a wrong address asks for another paste', () async {
      final outcome = await finish(
        _RefusingTransport('mcpSignInWrongAddress', 'Not this sign-in.'),
      );

      expect(outcome.status, AgentChatMcpSignInFinishStatus.retry);
      expect(outcome.error, 'Not this sign-in.');
    });

    test('an expired or failed sign-in must start again', () async {
      for (final code in <String>['mcpSignInExpired', 'mcpSignInFailed']) {
        final outcome = await finish(_RefusingTransport(code, 'Ended.'));
        expect(outcome.status, AgentChatMcpSignInFinishStatus.ended);
        expect(outcome.error, 'Ended.');
      }
    });

    test('a runtime without the verb ends the sign-in', () async {
      final transport = AgentChatContractTransport();

      final outcome = await finish(transport);

      expect(outcome.status, AgentChatMcpSignInFinishStatus.ended);
      expect(transport.requests, isEmpty);
    });
  });
}

/// A runtime that refuses every request with [code].
final class _RefusingTransport implements AgentChatTransport {
  _RefusingTransport(this.code, this.message);

  final String code;
  final String message;

  @override
  Stream<AgentChatTransportEvent> get events => const Stream.empty();

  @override
  Future<bool> supportsCapability(String capability) async => true;

  @override
  Future<Map<String, Object?>> request(
    String type,
    Map<String, Object?> payload, {
    Duration? timeout,
  }) async => throw AgentChatRequestException(message: message, code: code);
}
