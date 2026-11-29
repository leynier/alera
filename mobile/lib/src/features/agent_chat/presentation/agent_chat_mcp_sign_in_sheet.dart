import 'dart:async';

import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// T3 Code 669d8941e2's `McpSignInSheet`: signs an agent's MCP server in from
/// the notice that says it needs one. The agent keeps the credential; the
/// person approves in the phone's browser, then pastes back the address it
/// lands on, which is often a localhost page on the agent's machine that
/// never loads on the phone. Resolves to true once the server is signed in.
Future<bool> showAgentChatMcpSignInSheet(
  BuildContext context, {
  required AgentChatLifecycleRepository lifecycle,
  required AgentChatRef chat,
  required String server,
  required String Function() requestId,
  required Future<bool> Function(Uri url) openUrl,
}) async =>
    await showModalBottomSheet<bool>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (context) => AgentChatMcpSignInSheet(
        lifecycle: lifecycle,
        chat: chat,
        server: server,
        requestId: requestId,
        openUrl: openUrl,
      ),
    ) ??
    false;

class const AgentChatMcpSignInSheet({
  super.key,
  required final AgentChatLifecycleRepository lifecycle,
  required final AgentChatRef chat,
  required final String server,
  required final String Function() requestId,
  required final Future<bool> Function(Uri url) openUrl,
}) extends StatefulWidget {
  @override
  State<AgentChatMcpSignInSheet> createState() =>
      _AgentChatMcpSignInSheetState();
}

class _AgentChatMcpSignInSheetState extends State<AgentChatMcpSignInSheet> {
  final TextEditingController _callback = TextEditingController();
  Uri? _url;
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _callback.dispose();
    super.dispose();
  }

  void _close(bool signedIn) {
    if (mounted) Navigator.of(context).pop(signedIn);
  }

  Future<void> _openSignInPage() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    var page = _url;
    if (page == null) {
      final outcome = await startAgentChatMcpSignIn(
        lifecycle: widget.lifecycle,
        chat: widget.chat,
        requestId: widget.requestId(),
        server: widget.server,
      );
      if (!mounted) return;
      final start = outcome.start;
      if (start == null) {
        setState(() {
          _busy = false;
          _error = outcome.error;
        });
        return;
      }
      page = start.authorizationUrl;
      if (page == null) return _close(true);
      _url = page;
    }
    setState(() => _busy = false);
    if (!await widget.openUrl(page) && mounted) {
      setState(() => _error = 'Could not open the sign-in page.');
    }
  }

  Future<void> _finish() async {
    if (_busy || _callback.text.trim().isEmpty) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    final outcome = await finishAgentChatMcpSignIn(
      lifecycle: widget.lifecycle,
      chat: widget.chat,
      requestId: widget.requestId(),
      server: widget.server,
      callbackUrl: _callback.text,
    );
    if (!mounted) return;
    if (outcome.status == AgentChatMcpSignInFinishStatus.signedIn) {
      unawaited(HapticFeedback.lightImpact());
      return _close(true);
    }
    setState(() {
      _busy = false;
      _error = outcome.error;
      // The sign-in ended; the next press starts a new one.
      if (outcome.status == AgentChatMcpSignInFinishStatus.ended) {
        _url = null;
        _callback.clear();
      }
    });
  }

  Future<void> _copy(Uri url) async {
    await Clipboard.setData(ClipboardData(text: url.toString()));
    if (!mounted) return;
    ScaffoldMessenger.maybeOf(
      context,
    )?.showSnackBar(const SnackBar(content: Text('Copied the sign-in link.')));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final url = _url;
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space16,
            0,
            AleraTokens.space16,
            AleraTokens.space16,
          ),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            spacing: AleraTokens.space12,
            children: <Widget>[
              Text(
                'Sign in to ${widget.server}',
                style: theme.textTheme.titleMedium,
              ),
              Text(
                agentChatMcpSignInPasteHint,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              OutlinedButton(
                key: const ValueKey<String>('agent-chat-mcp-sign-in-open'),
                onPressed: _busy ? null : () => unawaited(_openSignInPage()),
                child: const Text('Open Sign-In Page'),
              ),
              if (url != null) ...<Widget>[
                TextButton(
                  key: const ValueKey<String>('agent-chat-mcp-sign-in-copy'),
                  onPressed: () => unawaited(_copy(url)),
                  child: const Text('Copy Link'),
                ),
                TextField(
                  key: const ValueKey<String>(
                    'agent-chat-mcp-sign-in-callback',
                  ),
                  controller: _callback,
                  enabled: !_busy,
                  autocorrect: false,
                  enableSuggestions: false,
                  enableIMEPersonalizedLearning: false,
                  keyboardType: TextInputType.url,
                  maxLength: agentChatMcpSignInMaxCallbackLength,
                  maxLines: 1,
                  textInputAction: .done,
                  decoration: const InputDecoration(
                    counterText: '',
                    labelText: 'Address of the page your browser opened',
                    hintText: 'http://127.0.0.1:…/callback?code=…',
                  ),
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) => unawaited(_finish()),
                ),
              ],
              if (_error case final error?)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    error,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      color: AleraTokens.error,
                    ),
                  ),
                ),
              if (url != null)
                FilledButton(
                  key: const ValueKey<String>('agent-chat-mcp-sign-in-finish'),
                  onPressed: _busy || _callback.text.trim().isEmpty
                      ? null
                      : () => unawaited(_finish()),
                  child: Text(_busy ? 'Finishing…' : 'Finish Sign-In'),
                ),
              TextButton(
                onPressed: () => _close(false),
                child: const Text('Cancel'),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
