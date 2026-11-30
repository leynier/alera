import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:material_ui/material_ui.dart';

/// An MCP form: text, number, yes/no and choice fields, a choice with a
/// typed companion also offering Other. Richer schemas never reach this
/// widget; the card offers Decline and Cancel for those.
class const AgentChatElicitationForm({
  super.key,
  required final AgentChatElicitation elicitation,
  required final bool enabled,
  required final ValueChanged<Map<String, Object?>> onSubmit,
}) extends StatefulWidget {
  @override
  State<AgentChatElicitationForm> createState() =>
      _AgentChatElicitationFormState();
}

class _AgentChatElicitationFormState extends State<AgentChatElicitationForm> {
  late final List<AgentChatElicitationSchemaField> _fields =
      widget.elicitation.fields ?? const <AgentChatElicitationSchemaField>[];
  final Map<String, TextEditingController> _text =
      <String, TextEditingController>{};
  final Map<String, bool> _flags = <String, bool>{};
  final Map<String, Set<String>> _picked = <String, Set<String>>{};
  final Set<String> _missing = <String>{};
  final GlobalKey<FormState> _form = GlobalKey<FormState>();

  @override
  void initState() {
    super.initState();
    for (final field in _fields) {
      final initial = field.initial;
      switch (field.type) {
        case .boolean:
          _flags[field.key] = initial == true;
        case .choice || .multiChoice:
          _picked[field.key] = <String>{
            for (final value in <Object?>[
              ...?(initial is List ? initial : null),
              if (initial is String) initial,
            ])
              if (field.choices.any((choice) => choice.value == value))
                value! as String,
          };
          if (field.companion case final companion?) {
            _text[companion] = TextEditingController();
          }
        case _:
          _text[field.key] = TextEditingController(
            text: initial?.toString() ?? '',
          );
      }
    }
  }

  @override
  void dispose() {
    for (final controller in _text.values) {
      controller.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Form(
      key: _form,
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space8,
        children: <Widget>[
          for (final field in _fields) _field(field),
          Align(
            alignment: Alignment.centerRight,
            child: FilledButton(
              onPressed: widget.enabled ? _submit : null,
              child: const Text('Submit'),
            ),
          ),
        ],
      ),
    );
  }

  Widget _field(AgentChatElicitationSchemaField field) {
    final label = field.label;
    final description = field.helper;
    if (field.type == .boolean) {
      return SwitchListTile(
        contentPadding: EdgeInsets.zero,
        title: Text(label),
        subtitle: description == null ? null : Text(description),
        value: _flags[field.key] ?? false,
        onChanged: widget.enabled
            ? (value) => setState(() => _flags[field.key] = value)
            : null,
      );
    }
    if (field.isChoice) return _choices(field);
    final numeric = field.type == .number || field.type == .integer;
    return TextFormField(
      controller: _text[field.key],
      enabled: widget.enabled,
      keyboardType: numeric
          ? const TextInputType.numberWithOptions(decimal: true, signed: true)
          : TextInputType.text,
      decoration: InputDecoration(labelText: label, helperText: description),
      validator: (text) {
        final value = text?.trim() ?? '';
        if (value.isEmpty) return field.isRequired ? 'Required' : null;
        if (field.type == .integer && int.tryParse(value) == null) {
          return 'Enter a whole number';
        }
        if (field.type == .number && num.tryParse(value) == null) {
          return 'Enter a number';
        }
        return null;
      },
    );
  }

  Widget _choices(AgentChatElicitationSchemaField field) {
    final theme = Theme.of(context);
    final picked = _picked[field.key] ?? <String>{};
    final companion = field.companion == null ? null : _text[field.companion];
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        Text(
          field.isRequired ? '${field.label} *' : field.label,
          style: theme.textTheme.titleSmall,
        ),
        if (field.helper case final helper?)
          Text(helper, style: theme.textTheme.bodySmall),
        for (final choice in field.choices)
          // Tiles paint on the nearest Material, not the card's background.
          Material(
            type: MaterialType.transparency,
            child: CheckboxListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(choice.label),
              subtitle: choice.description == null
                  ? null
                  : Text(choice.description!),
              value: picked.contains(choice.value),
              onChanged: widget.enabled
                  ? (value) => setState(() {
                      if (field.type == .choice) picked.clear();
                      value == true
                          ? picked.add(choice.value)
                          : picked.remove(choice.value);
                      _picked[field.key] = picked;
                      _missing.remove(field.key);
                    })
                  : null,
            ),
          ),
        if (companion != null)
          TextFormField(
            controller: companion,
            enabled: widget.enabled,
            decoration: const InputDecoration(labelText: 'Other'),
            onChanged: (_) => setState(() => _missing.remove(field.key)),
          ),
        if (_missing.contains(field.key))
          Text(
            'Choose an answer',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.error,
            ),
          ),
      ],
    );
  }

  String _typed(AgentChatElicitationSchemaField field) =>
      field.companion == null ? '' : _text[field.companion]!.text.trim();

  void _submit() {
    final missing = <String>{
      for (final field in _fields)
        if (field.isChoice &&
            field.isRequired &&
            (_picked[field.key]?.isEmpty ?? true) &&
            _typed(field).isEmpty)
          field.key,
    };
    setState(
      () => _missing
        ..clear()
        ..addAll(missing),
    );
    final valid = _form.currentState?.validate() ?? false;
    if (!valid || missing.isNotEmpty) return;
    final content = <String, Object?>{};
    for (final field in _fields) {
      switch (field.type) {
        case .boolean:
          content[field.key] = _flags[field.key] ?? false;
        case .choice || .multiChoice:
          final picked = <String>[
            for (final choice in field.choices)
              if (_picked[field.key]?.contains(choice.value) ?? false)
                choice.value,
          ];
          if (picked.isNotEmpty) {
            content[field.key] = field.type == .multiChoice
                ? picked
                : picked.single;
          }
          if (field.companion case final companion?
              when _typed(field).isNotEmpty) {
            content[companion] = _typed(field);
          }
        case _:
          final text = _text[field.key]!.text;
          if (text.trim().isEmpty) continue;
          content[field.key] = switch (field.type) {
            .integer => int.parse(text.trim()),
            .number => num.parse(text.trim()),
            _ => text,
          };
      }
    }
    widget.onSubmit(content);
  }
}
