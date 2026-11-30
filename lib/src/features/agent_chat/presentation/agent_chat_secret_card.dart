import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

/// A secret the agent asked for with `request_secret`
/// (`agentChatSecretRequestsV1`): one masked value, or up to 8 named values
/// (`fields`), each masked or plain. The values go to the host's secret
/// broker through `agentChat.secret.provide` and never into the chat; the
/// fields are cleared once the card leaves, and nothing keeps a draft.
class AgentChatSecretCard extends StatefulWidget {
  const AgentChatSecretCard({
    super.key,
    required this.request,
    required this.responding,
    required this.enabled,
    required this.onProvide,
    this.onOpenUrl,
    this.takeFocus = false,
  });

  final AgentChatRequest request;
  final bool responding;
  final bool enabled;

  /// Saves the values, or declines with a response that has none.
  final ValueChanged<AgentChatSecretResponse> onProvide;

  /// Opens the card's sign-in or setup page.
  final ValueChanged<String>? onOpenUrl;
  final bool takeFocus;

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

  bool get _complete => _values.every((value) => value.text.isNotEmpty);

  void _save() {
    if (!_complete || !_active) return;
    final response = _fields.length == 1 && _fields.first.name == null
        ? AgentChatSecretResponse(_values.single.text)
        : AgentChatSecretResponse(
            null,
            values: <String, String>{
              for (var index = 0; index < _fields.length; index += 1)
                _fields[index].name!: _values[index].text,
            },
          );
    _revealed.fillRange(0, _revealed.length, false);
    for (final value in _values) {
      value.clear();
    }
    widget.onProvide(response);
  }

  bool get _active => widget.enabled && !widget.responding;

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
      autofocus: widget.takeFocus && index == 0,
      enabled: _active,
      obscureText: field.masked && !_revealed[index],
      autocorrect: false,
      enableSuggestions: false,
      enableIMEPersonalizedLearning: false,
      maxLines: 1,
      textInputAction: index == _fields.length - 1 ? .done : .next,
      decoration: InputDecoration(
        isDense: true,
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
    final detail = agentChatJsonString(request.detail);
    final url = request.url;
    final open = widget.onOpenUrl;
    return Material(
      color: AleraTokens.surfaceElevated,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        side: const BorderSide(color: AleraTokens.borderSubtle),
      ),
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space12),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space8,
          children: <Widget>[
            Text(
              agentChatJsonString(request.title) ?? 'Secret Requested',
              style: theme.textTheme.titleSmall?.copyWith(fontWeight: .w600),
            ),
            if (detail != null)
              SelectableText(detail, style: theme.textTheme.bodyMedium),
            if (url != null && open != null)
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: OutlinedButton.icon(
                  key: const ValueKey<String>('agent-chat-secret-url'),
                  onPressed: () => open(url),
                  icon: const Icon(AleraIcons.external),
                  label: const Text('Open Sign-in Page'),
                ),
              ),
            for (var index = 0; index < _fields.length; index += 1)
              _field(index),
            Text(
              'Only the host stores these values. The agent gets private '
              'files or a one-use reference, never the text.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
            Wrap(
              spacing: AleraTokens.space8,
              runSpacing: AleraTokens.space8,
              children: <Widget>[
                FilledButton(
                  onPressed: _active && _complete ? _save : null,
                  child: const Text('Save Secret'),
                ),
                TextButton(
                  onPressed: _active
                      ? () => widget.onProvide(
                          const AgentChatSecretResponse(null),
                        )
                      : null,
                  child: const Text('Decline'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
