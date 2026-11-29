import 'package:alera_agent_chat/src/agent_chat_error_message.dart';
import 'package:alera_agent_chat/src/agent_chat_item.dart';
import 'package:alera_agent_chat/src/agent_chat_json.dart';
import 'package:alera_agent_chat/src/agent_chat_lifecycle_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_transport.dart';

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

/// The longest pasted callback address the runtime accepts.
const int agentChatMcpSignInMaxCallbackLength = 16384;

/// Tells the person what to do after approving in the browser.
const String agentChatMcpSignInPasteHint =
    'Approve access in your browser. It then opens a page that may not '
    "load: copy that page's address and paste it here.";

/// How [finishAgentChatMcpSignIn] ended.
enum AgentChatMcpSignInFinishStatus {
  /// The agent took the address and the server is signed in.
  signedIn,

  /// The address was not taken, but the sign-in still waits: paste again.
  retry,

  /// The sign-in failed, expired or the agent session ended: start again.
  ended,
}

typedef AgentChatMcpSignInFinish = ({
  AgentChatMcpSignInFinishStatus status,
  String? error,
});

/// The runtime codes that end a sign-in rather than ask for another paste.
const Set<String> _endingCodes = <String>{
  'mcpSignInExpired',
  'mcpSignInFailed',
  'providerUnavailable',
  'unsupported',
};

/// Hands [callbackUrl] to [chat]'s live agent to finish [server]'s pending
/// sign-in. It never throws.
Future<AgentChatMcpSignInFinish> finishAgentChatMcpSignIn({
  required AgentChatLifecycleRepository lifecycle,
  required AgentChatRef chat,
  required String requestId,
  required String server,
  required String callbackUrl,
}) async {
  final pasted = callbackUrl.trim();
  if (pasted.isEmpty || pasted.length > agentChatMcpSignInMaxCallbackLength) {
    return (
      status: AgentChatMcpSignInFinishStatus.retry,
      error: 'Paste the whole address your browser went to after you approved.',
    );
  }
  try {
    await lifecycle.completeMcpSignIn(
      chat,
      requestId: requestId,
      server: server,
      callbackUrl: pasted,
    );
    return (status: AgentChatMcpSignInFinishStatus.signedIn, error: null);
  } on Object catch (error) {
    final ends =
        error is AgentChatCapabilityRequired ||
        (error is AgentChatRequestException &&
            _endingCodes.contains(error.code));
    return (
      status: ends
          ? AgentChatMcpSignInFinishStatus.ended
          : AgentChatMcpSignInFinishStatus.retry,
      error: agentChatErrorMessage(error),
    );
  }
}
