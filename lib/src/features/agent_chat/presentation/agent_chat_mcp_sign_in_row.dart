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
/// how it ended. When the runtime has `agentChat.mcpSignIn.complete`, the row
/// then offers a field for the address the browser landed on after approval,
/// often a localhost page on another machine that never loads, and hands it
/// to the agent to finish the sign-in.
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
  bool _finishing = false;
  String? _error;
  AgentChatMcpSignInStart? _start;
  final TextEditingController _callback = TextEditingController();

  AgentChatMcpSignIn get _signIn => AgentChatMcpSignIn.fromItem(widget.item)!;

  @override
  void didUpdateWidget(AgentChatMcpSignInRow oldWidget) {
    super.didUpdateWidget(oldWidget);
    final before = AgentChatMcpSignIn.fromItem(oldWidget.item)?.status;
    // The runtime settled the sign-in elsewhere: in a browser on the agent's
    // machine, or when it expired. The address is no longer wanted.
    if (before == AgentChatMcpSignInStatus.pending &&
        _signIn.status != AgentChatMcpSignInStatus.pending) {
      _start = null;
      _callback.clear();
    }
  }

  @override
  void dispose() {
    _callback.dispose();
    super.dispose();
  }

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
    final pastes =
        ref
            .watch(
              agentChatCapabilityProvider(
                AgentChatWire.mcpSignInCompleteCapability,
              ),
            )
            .value ??
        false;
    final offers = supported && chat != null && signIn.offersSignIn;
    final url = signIn.offersSignIn ? _start?.authorizationUrl : null;
    final pasting = url != null && pastes && offers;
    final lines = <String>[
      ?signIn.statusLine,
      if (pasting)
        agentChatMcpSignInPasteHint
      else if (url != null && _start!.completesOnHost)
        'If the page after you approve does not load, open the link on the '
            'machine running the agent.',
      if (_finishing) 'Finishing the sign-in to ${signIn.server}…',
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
                        onPressed: _starting || _finishing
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
                if (pasting) _pasteField(chat),
              ],
            ),
          ),
      ],
    );
  }

  Widget _pasteField(AgentChatRef chat) => Row(
    spacing: AleraTokens.space4,
    children: <Widget>[
      Expanded(
        child: TextField(
          key: ValueKey<String>(
            'agent-chat-mcp-sign-in-callback-${widget.item.id}',
          ),
          controller: _callback,
          enabled: !_finishing,
          autocorrect: false,
          enableSuggestions: false,
          enableIMEPersonalizedLearning: false,
          keyboardType: TextInputType.url,
          maxLength: agentChatMcpSignInMaxCallbackLength,
          maxLines: 1,
          textInputAction: .done,
          decoration: const InputDecoration(
            isDense: true,
            counterText: '',
            labelText: 'Address of the page your browser opened',
            hintText: 'http://127.0.0.1:…/callback?code=…',
          ),
          onChanged: (_) => setState(() {}),
          onSubmitted: (_) => unawaited(_finish(chat)),
        ),
      ),
      FilledButton(
        key: ValueKey<String>(
          'agent-chat-mcp-sign-in-finish-${widget.item.id}',
        ),
        onPressed: _finishing || _callback.text.trim().isEmpty
            ? null
            : () => unawaited(_finish(chat)),
        child: const Text('Finish Sign-In'),
      ),
    ],
  );

  Future<void> _finish(AgentChatRef chat) async {
    if (_finishing || _callback.text.trim().isEmpty) return;
    final server = _signIn.server;
    setState(() {
      _finishing = true;
      _error = null;
    });
    final outcome = await finishAgentChatMcpSignIn(
      lifecycle: ref.read(agentChatLifecycleRepositoryProvider),
      chat: chat,
      requestId: ref.read(agentChatIdGeneratorProvider)(),
      server: server,
      callbackUrl: _callback.text,
    );
    if (!mounted) return;
    setState(() {
      _finishing = false;
      _error = outcome.error;
      if (outcome.status != AgentChatMcpSignInFinishStatus.retry) {
        _start = null;
        _callback.clear();
      }
    });
    if (outcome.status == AgentChatMcpSignInFinishStatus.signedIn) {
      AleraToast.publish(
        message: 'Signed in to $server.',
        tone: AleraToastTone.success,
      );
    }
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
      _callback.clear();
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
