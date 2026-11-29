import 'package:alera_agent_chat/src/agent_chat_error_message.dart';
import 'package:alera_agent_chat/src/agent_chat_item.dart';
import 'package:alera_agent_chat/src/agent_chat_json.dart';
import 'package:alera_agent_chat/src/agent_chat_lifecycle_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_repository.dart';

/// Where a notice's MCP server sign-in stands (`agentChatMcpSignInV1`).
enum AgentChatMcpSignInStatus {
  required,
  pending,
  signedIn,
  failed;

  static AgentChatMcpSignInStatus fromJson(Object? value) => agentChatWireEnum(
    value,
    AgentChatMcpSignInStatus.values,
    AgentChatMcpSignInStatus.required,
  );
}

/// T3 Code 669d8941e2: a notice whose agent reported an MCP server that
/// needs an OAuth sign-in. The runtime keeps it in `data.mcpSignIn`.
final class const AgentChatMcpSignIn({
  required final String server,
  required final AgentChatMcpSignInStatus status,
  final String? error,
}) {
  static AgentChatMcpSignIn? fromItem(AgentChatItem item) {
    if (item.type != AgentChatItemType.notice) return null;
    final payload = item.data['mcpSignIn'];
    if (payload is! Map) return null;
    final json = agentChatJsonMap(payload);
    final server = agentChatJsonString(json['server'])?.trim();
    if (server == null || server.isEmpty) return null;
    return AgentChatMcpSignIn(
      server: server,
      status: AgentChatMcpSignInStatus.fromJson(json['status']),
      error: agentChatJsonString(json['error']),
    );
  }

  /// Whether the notice offers Sign In: it is not signed in yet.
  bool get offersSignIn => status != AgentChatMcpSignInStatus.signedIn;

  /// The line under the notice, or null when it needs none.
  String? get statusLine => switch (status) {
    .required => null,
    .pending => 'Waiting for you to approve the sign-in to $server.',
    .signedIn => 'Signed in to $server.',
    .failed =>
      error == null
          ? 'The sign-in to $server did not finish.'
          : 'The sign-in to $server did not finish: $error',
  };
}

/// What `agentChat.mcpSignIn` started.
final class const AgentChatMcpSignInStart({
  /// The page to approve the sign-in on; null when none was needed.
  final Uri? authorizationUrl,

  /// The page the browser returns to after approval listens on the agent's
  /// machine, so only a browser there can finish the sign-in.
  final bool completesOnHost = true,
  final bool signedIn = false,
}) {
  /// Reads the runtime's answer; an address other than `http(s)` is never
  /// opened.
  static AgentChatMcpSignInStart fromJson(AgentChatJson json) {
    final url = Uri.tryParse(
      agentChatJsonString(json['authorizationUrl'])?.trim() ?? '',
    );
    final opens =
        url != null && (url.isScheme('https') || url.isScheme('http'));
    final signedIn = agentChatJsonBool(json['signedIn']);
    if (!opens && !signedIn) {
      throw const FormatException('The runtime returned no sign-in page.');
    }
    return AgentChatMcpSignInStart(
      authorizationUrl: opens ? url : null,
      completesOnHost: agentChatJsonBool(json['completesOnHost'], true),
      signedIn: signedIn,
    );
  }
}

/// Explains where [server]'s sign-in page must be opened when the device
/// showing it is not the agent's machine.
String agentChatMcpSignInHostOnlyMessage(String server) =>
    'Open this link in a browser on the machine running the agent. After you '
    'approve, the browser returns to a page on that machine, which finishes '
    'the sign-in to $server.';

/// How [startAgentChatMcpSignIn] ended: the start, or why it failed.
typedef AgentChatMcpSignInOutcome = ({
  AgentChatMcpSignInStart? start,
  String? error,
});

/// Starts [server]'s sign-in on [chat]'s live agent. It never throws.
Future<AgentChatMcpSignInOutcome> startAgentChatMcpSignIn({
  required AgentChatLifecycleRepository lifecycle,
  required AgentChatRef chat,
  required String requestId,
  required String server,
}) async {
  try {
    final start = await lifecycle.mcpSignIn(
      chat,
      requestId: requestId,
      server: server,
    );
    return (start: start, error: null);
  } on Object catch (error) {
    return (start: null, error: agentChatErrorMessage(error));
  }
}
