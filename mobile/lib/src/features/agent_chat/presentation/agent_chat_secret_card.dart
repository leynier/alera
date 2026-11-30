import 'dart:async';

import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_request_card.dart';
import 'package:alera_mobile/src/features/updater/infra/mobile_external_browser.dart';
import 'package:material_ui/material_ui.dart';

/// A secret the agent asked for with `request_secret`
/// (`agentChatSecretRequestsV1`): one masked value, or up to 8 named values
/// (`fields`), each masked or plain. The values go to the host's secret
/// broker through `agentChat.secret.provide` and never into the chat; the
/// fields are cleared once they are sent or the card leaves.
class AgentChatSecretCard extends StatefulWidget {
  const AgentChatSecretCard({
    super.key,
    required this.request,
    required this.enabled,
    required this.onRespond,
    this.openUrl = openMobileExternalBrowser,
  });

  final AgentChatRequest request;
  final bool enabled;
  final AgentChatRespond onRespond;

  /// Opens the card's sign-in or setup page.
  final Future<bool> Function(Uri url) openUrl;

  @override
  State<AgentChatSecretCard> createState() => _AgentChatSecretCardState();
}

/// One field of the card: the single `value`, or a named one.
class const _Field({
  required final String? name,
  required final String label,
  required final String? placeholder,
  required final bool masked,
});

class _AgentChatSecretCardState extends State<AgentChatSecretCard> {
  late final List<_Field> _fields = _fieldsOf(widget.request);
  late final List<TextEditingController> _values = <TextEditingController>[
    for (final _ in _fields) TextEditingController(),
  ];

  // Off again for every new card: the person reveals a value on purpose.
  late final List<bool> _revealed = List<bool>.filled(_fields.length, false);
  bool _sending = false;

  static List<_Field> _fieldsOf(AgentChatRequest request) {
    final fields = request.secretFields;
    if (fields.isEmpty) {
      return <_Field>[
        _Field(
          name: null,
          label: '',
          placeholder: request.placeholder,
          masked: true,
        ),
      ];
    }
    return <_Field>[
      for (final field in fields)
        _Field(
          name: field.id,
          label: field.header.isEmpty ? field.question : field.header,
          placeholder: field.placeholder,
          masked: field.masked,
        ),
    ];
  }

  @override
  void initState() {
    super.initState();
    for (final value in _values) {
      value.addListener(_changed);
    }
  }

  void _changed() => setState(() {});

  @override
  void dispose() {
    for (final value in _values) {
      value
        ..removeListener(_changed)
        ..clear()
        ..dispose();
    }
    super.dispose();
  }

  bool get _active => widget.enabled && !_sending;

  bool get _complete => _values.every((value) => value.text.isNotEmpty);

  AgentChatSecretResponse _answer() =>
      _fields.length == 1 && _fields.first.name == null
      ? AgentChatSecretResponse(_values.single.text)
      : AgentChatSecretResponse(
          null,
          values: <String, String>{
            for (var index = 0; index < _fields.length; index += 1)
              _fields[index].name!: _values[index].text,
          },
        );

  Future<void> _provide(AgentChatSecretResponse response) async {
    if (!_active) return;
    setState(() {
      _sending = true;
      _revealed.fillRange(0, _revealed.length, false);
    });
    for (final value in _values) {
      value.clear();
    }
    try {
      await widget.onRespond(widget.request, response);
    } finally {
      if (mounted) setState(() => _sending = false);
    }
  }

  void _save() {
    if (_complete) unawaited(_provide(_answer()));
  }

  Widget _visibilityToggle(int index) => IconButton(
    key: ValueKey<String>(
      index == 0
          ? 'agent-chat-secret-visibility'
          : 'agent-chat-secret-visibility-$index',
    ),
    tooltip: _revealed[index] ? 'Hide Secret' : 'Show Secret',
    onPressed: _active
        ? () => setState(() => _revealed[index] = !_revealed[index])
        : null,
    icon: Icon(_revealed[index] ? AleraIcons.hidden : AleraIcons.visible),
  );

  Widget _field(int index) {
    final field = _fields[index];
    return TextField(
      key: ValueKey<String>(
        index == 0
            ? 'agent-chat-secret-field'
            : 'agent-chat-secret-field-$index',
      ),
      controller: _values[index],
      enabled: _active,
      obscureText: field.masked && !_revealed[index],
      autocorrect: false,
      enableSuggestions: false,
      enableIMEPersonalizedLearning: false,
      maxLines: 1,
      // Null keeps Android's autofill from offering saved logins: this is a
      // value for the agent's host, not the person's password.
      autofillHints: null,
      textInputAction: index == _fields.length - 1 ? .done : .next,
      decoration: InputDecoration(
        labelText: field.label.isEmpty ? null : field.label,
        hintText: field.placeholder ?? (field.masked ? 'Secret value' : null),
        suffixIcon: field.masked ? _visibilityToggle(index) : null,
      ),
      onSubmitted: (_) => _save(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final request = widget.request;
    final detail = request.detail?.trim() ?? '';
    final url = Uri.tryParse(request.url ?? '');
    return Container(
      padding: const EdgeInsets.all(AleraTokens.space12),
      decoration: BoxDecoration(
        color: AleraTokens.surfaceElevated,
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        border: Border.all(color: AleraTokens.warning),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space8,
        children: <Widget>[
          Row(
            children: <Widget>[
              const Icon(
                AleraIcons.notifications,
                size: AleraTokens.space16,
                color: AleraTokens.warning,
              ),
              const SizedBox(width: AleraTokens.space8),
              Expanded(
                child: Text(
                  request.title ?? 'Secret Requested',
                  style: theme.textTheme.titleSmall,
                ),
              ),
            ],
          ),
          if (detail.isNotEmpty) Text(detail),
          if (url != null && url.hasScheme)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: OutlinedButton.icon(
                key: const ValueKey<String>('agent-chat-secret-url'),
                onPressed: () => unawaited(widget.openUrl(url)),
                icon: const Icon(
                  AleraIcons.external,
                  size: AleraTokens.space16,
                ),
                label: const Text('Open Sign-in Page'),
              ),
            ),
          for (var index = 0; index < _fields.length; index += 1) _field(index),
          Text(
            'Only the host stores these values. The agent gets private files '
            'or a one-use reference, never the text.',
            style: theme.textTheme.bodySmall?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space4,
            children: <Widget>[
              FilledButton(
                onPressed: _active && _complete ? _save : null,
                child: const Text('Save Secret'),
              ),
              OutlinedButton(
                onPressed: _active
                    ? () => unawaited(
                        _provide(const AgentChatSecretResponse(null)),
                      )
                    : null,
                child: const Text('Decline'),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
