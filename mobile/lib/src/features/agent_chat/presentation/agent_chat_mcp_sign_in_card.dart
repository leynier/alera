import 'dart:async';

import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_item_rows.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_mcp_sign_in_sheet.dart';
import 'package:alera_mobile/src/features/updater/infra/mobile_external_browser.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:uuid/uuid.dart';

const Uuid _uuid = Uuid();

/// T3 Code 669d8941e2's MCP warning on the phone: Sign In has the agent start
/// its own sign-in. The page opens here only when the address it returns to
/// after approval is reachable from the phone; a page on the agent's machine
/// is offered as a link to copy and open there instead. A runtime with
/// `agentChat.mcpSignIn.complete` opens [AgentChatMcpSignInSheet] instead,
/// which takes back the address the phone's browser lands on.
class const AgentChatMcpSignInCard({
  super.key,
  required final AgentChatItem item,
  required final AgentChatMcpSignIn signIn,

  /// Opens a page in the phone's browser; the system browser by default.
  final Future<bool> Function(Uri url)? openUrl,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentChatMcpSignInCard> createState() =>
      _AgentChatMcpSignInCardState();
}

class _AgentChatMcpSignInCardState
    extends ConsumerState<AgentChatMcpSignInCard> {
  bool _starting = false;
  String? _error;
  AgentChatMcpSignInStart? _start;

  @override
  Widget build(BuildContext context) {
    final signIn = widget.signIn;
    final scope = AgentChatScope.maybeOf(context);
    final supported =
        scope != null &&
        (ref
                .watch(
                  agentChatCapabilityProvider(
                    scope.hostId,
                    AgentChatWire.mcpSignInCapability,
                  ),
                )
                .value ??
            false);
    final pastes =
        scope != null &&
        (ref
                .watch(
                  agentChatCapabilityProvider(
                    scope.hostId,
                    AgentChatWire.mcpSignInCompleteCapability,
                  ),
                )
                .value ??
            false);
    final hostOnly = signIn.offersSignIn && _start?.completesOnHost == true
        ? _start?.authorizationUrl
        : null;
    final lines = <String>[
      if (widget.item.text.trim().isNotEmpty) widget.item.text,
      ?signIn.statusLine,
      if (hostOnly != null) agentChatMcpSignInHostOnlyMessage(signIn.server),
      ?_error,
    ];
    final failed =
        _error != null || signIn.status == AgentChatMcpSignInStatus.failed;
    return AgentChatNoticeCard(
      title: widget.item.title ?? 'MCP server ${signIn.server} needs a sign-in',
      body: lines.isEmpty ? null : lines.join('\n\n'),
      tone: signIn.status == AgentChatMcpSignInStatus.signedIn
          ? AleraTokens.success
          : failed
          ? AleraTokens.error
          : AleraTokens.warning,
      icon: AleraIcons.warning,
      action: supported && signIn.offersSignIn
          ? Wrap(
              spacing: AleraTokens.space8,
              children: <Widget>[
                TextButton(
                  key: ValueKey<String>(
                    'agent-chat-mcp-sign-in-${widget.item.id}',
                  ),
                  onPressed: _starting
                      ? null
                      : () => unawaited(_signIn(scope.hostId, scope, pastes)),
                  child: Text(
                    signIn.status == AgentChatMcpSignInStatus.required
                        ? 'Sign In'
                        : 'Sign In Again',
                  ),
                ),
                if (hostOnly != null)
                  TextButton(
                    key: ValueKey<String>(
                      'agent-chat-mcp-sign-in-copy-${widget.item.id}',
                    ),
                    onPressed: () => unawaited(_copy(hostOnly)),
                    child: const Text('Copy Link'),
                  ),
              ],
            )
          : null,
    );
  }

  Future<void> _signIn(String hostId, AgentChatScope scope, bool pastes) async {
    setState(() {
      _starting = true;
      _error = null;
    });
    final AgentChatLifecycleRepository lifecycle;
    try {
      lifecycle = (await ref.read(agentChatRepositoryProvider(hostId).future))
          .lifecycle;
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _starting = false;
        _error = agentChatErrorMessage(error);
      });
      return;
    }
    if (!mounted) return;
    final chat = AgentChatRef(
      chatId: scope.chatId,
      workspaceId: scope.workspaceId,
    );
    if (pastes) {
      setState(() => _starting = false);
      final signedIn = await showAgentChatMcpSignInSheet(
        context,
        lifecycle: lifecycle,
        chat: chat,
        server: widget.signIn.server,
        requestId: _uuid.v4,
        openUrl: widget.openUrl ?? openMobileExternalBrowser,
      );
      if (signedIn && mounted) {
        ScaffoldMessenger.maybeOf(context)?.showSnackBar(
          SnackBar(content: Text('Signed in to ${widget.signIn.server}.')),
        );
      }
      return;
    }
    final outcome = await startAgentChatMcpSignIn(
      lifecycle: lifecycle,
      chat: chat,
      requestId: _uuid.v4(),
      server: widget.signIn.server,
    );
    if (!mounted) return;
    setState(() {
      _starting = false;
      _error = outcome.error;
      _start = outcome.start;
    });
    final start = outcome.start;
    if (start?.authorizationUrl case final url? when !start!.completesOnHost) {
      final opened = await (widget.openUrl ?? openMobileExternalBrowser)(url);
      if (!opened && mounted) {
        setState(() => _error = 'Could not open the sign-in page.');
      }
    }
  }

  Future<void> _copy(Uri url) async {
    await Clipboard.setData(ClipboardData(text: url.toString()));
    if (!mounted) return;
    ScaffoldMessenger.maybeOf(
      context,
    )?.showSnackBar(const SnackBar(content: Text('Copied the sign-in link.')));
  }
}
