import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_activity_rows.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_timeline_context.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

/// T3 Code 669d8941e2's MCP warning: a notice whose agent reported an MCP
/// server that needs an OAuth sign-in offers Sign In when the runtime has
/// `agentChat.mcpSignIn`. The agent starts its own sign-in, the page opens in
/// the browser, and the runtime settles the notice once the agent reports
/// how it ended.
class const AgentChatMcpSignInRow({
  super.key,
  required final AgentChatItem item,
  required final String message,
  required final AgentChatTimelineActions actions,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentChatMcpSignInRow> createState() =>
      _AgentChatMcpSignInRowState();
}

class _AgentChatMcpSignInRowState extends ConsumerState<AgentChatMcpSignInRow> {
  bool _starting = false;
  String? _error;
  AgentChatMcpSignInStart? _start;

  AgentChatMcpSignIn get _signIn => AgentChatMcpSignIn.fromItem(widget.item)!;

  @override
  Widget build(BuildContext context) {
    final signIn = _signIn;
    final chat = widget.actions.chat;
    final supported =
        ref
            .watch(
              agentChatCapabilityProvider(AgentChatWire.mcpSignInCapability),
            )
            .value ??
        false;
    final offers = supported && chat != null && signIn.offersSignIn;
    final url = signIn.offersSignIn ? _start?.authorizationUrl : null;
    final lines = <String>[
      ?signIn.statusLine,
      if (url != null && _start!.completesOnHost)
        'If the page after you approve does not load, open the link on the '
            'machine running the agent.',
      ?_error,
    ];
    final style = Theme.of(context).textTheme.bodySmall?.copyWith(
      color: _error != null || signIn.status == AgentChatMcpSignInStatus.failed
          ? AleraTokens.error
          : AleraTokens.foregroundMuted,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        AgentChatNoticeRow(
          icon: signIn.status == AgentChatMcpSignInStatus.signedIn
              ? AleraIcons.info
              : AleraIcons.warning,
          message: widget.message,
        ),
        if (lines.isNotEmpty || offers)
          Padding(
            padding: const EdgeInsetsDirectional.only(
              start: AleraTokens.space6 * 2 + AleraTokens.iconSm,
              end: AleraTokens.space6,
              bottom: AleraTokens.space4,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: AleraTokens.space2,
              children: <Widget>[
                for (final line in lines) Text(line, style: style),
                if (offers)
                  Wrap(
                    spacing: AleraTokens.space4,
                    children: <Widget>[
                      TextButton(
                        key: ValueKey<String>(
                          'agent-chat-mcp-sign-in-${widget.item.id}',
                        ),
                        onPressed: _starting
                            ? null
                            : () => unawaited(_startSignIn(chat)),
                        child: Text(
                          signIn.status == AgentChatMcpSignInStatus.required
                              ? 'Sign In'
                              : 'Sign In Again',
                        ),
                      ),
                      if (url != null)
                        TextButton(
                          key: ValueKey<String>(
                            'agent-chat-mcp-sign-in-copy-${widget.item.id}',
                          ),
                          onPressed: () => unawaited(_copy(url)),
                          child: const Text('Copy Link'),
                        ),
                    ],
                  ),
              ],
            ),
          ),
      ],
    );
  }

  Future<void> _startSignIn(AgentChatRef chat) async {
    setState(() {
      _starting = true;
      _error = null;
    });
    final outcome = await startAgentChatMcpSignIn(
      lifecycle: ref.read(agentChatLifecycleRepositoryProvider),
      chat: chat,
      requestId: ref.read(agentChatIdGeneratorProvider)(),
      server: _signIn.server,
    );
    if (!mounted) return;
    setState(() {
      _starting = false;
      _error = outcome.error;
      _start = outcome.start;
    });
    if (outcome.start?.authorizationUrl case final url?) {
      widget.actions.onOpenLink(url.toString());
    }
  }

  Future<void> _copy(Uri url) async {
    await Clipboard.setData(ClipboardData(text: url.toString()));
    AleraToast.publish(
      message: 'Copied the sign-in link.',
      tone: AleraToastTone.success,
    );
  }
}
