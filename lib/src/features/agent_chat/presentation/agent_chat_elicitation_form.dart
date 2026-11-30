import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

/// What the user has entered in an MCP form, and whether it is valid. Only
/// an elicitation whose form Alera can render has fields.
class AgentChatElicitationForm {
  AgentChatElicitationForm(AgentChatElicitation? elicitation)
    : fields = elicitation != null && elicitation.hasSupportedForm
          ? elicitation.fields ?? const <AgentChatElicitationSchemaField>[]
          : const <AgentChatElicitationSchemaField>[] {
    for (final field in fields) {
      switch (field.type) {
        case .boolean:
          _flags[field.key] = field.initial == true;
        case .choice || .multiChoice:
          _picked[field.key] = <String>{
            for (final value in <Object?>[
              ...?(field.initial is List ? field.initial as List : null),
              if (field.initial is String) field.initial,
            ])
              if (field.choices.any((choice) => choice.value == value))
                value! as String,
          };
          if (field.companion case final companion?) {
            _text[companion] = TextEditingController();
          }
        case _:
          final initialText = _initialText(field.initial);
          _text[field.key] = TextEditingController(text: initialText);
          if (initialText.isNotEmpty) _checked.add(field.key);
      }
    }
  }

  final List<AgentChatElicitationSchemaField> fields;
  final Map<String, TextEditingController> _text =
      <String, TextEditingController>{};
  final Map<String, bool> _flags = <String, bool>{};
  final Map<String, Set<String>> _picked = <String, Set<String>>{};

  /// Fields whose errors are on screen: those the user edited and those the
  /// server prefilled. An untouched empty field stays quiet, while a bad
  /// default still shows why Accept is disabled.
  final Set<String> _checked = <String>{};

  static String _initialText(Object? initial) => switch (initial) {
    final String text => text,
    final num number => '$number',
    _ => '',
  };

  /// The text field of [field], or of its typed companion for a choice.
  TextEditingController? textOf(AgentChatElicitationSchemaField field) =>
      _text[field.companion ?? field.key];

  bool flagOf(AgentChatElicitationSchemaField field) =>
      _flags[field.key] ?? false;

  void setFlag(AgentChatElicitationSchemaField field, bool value) {
    _flags[field.key] = value;
  }

  bool isPicked(AgentChatElicitationSchemaField field, String value) =>
      _picked[field.key]?.contains(value) ?? false;

  /// Checks or unchecks [value]; a single choice keeps only the last one.
  void pick(AgentChatElicitationSchemaField field, String value, bool on) {
    final picked = _picked.putIfAbsent(field.key, () => <String>{});
    if (field.type == .choice) picked.clear();
    on ? picked.add(value) : picked.remove(value);
    _checked.add(field.key);
  }

  void markEdited(AgentChatElicitationSchemaField field) {
    _checked.add(field.key);
  }

  String? errorOf(AgentChatElicitationSchemaField field) {
    if (field.type == .boolean) return null;
    if (field.isChoice) {
      final typed = textOf(field)?.text.trim() ?? '';
      final empty = (_picked[field.key]?.isEmpty ?? true) && typed.isEmpty;
      return empty && field.isRequired ? 'Choose an answer.' : null;
    }
    final text = _text[field.key]?.text.trim() ?? '';
    if (text.isEmpty) {
      return field.isRequired ? 'This field is required.' : null;
    }
    return switch (field.type) {
      .integer when int.tryParse(text) == null => 'Enter a whole number.',
      .number when !(double.tryParse(text)?.isFinite ?? false) =>
        'Enter a number.',
      _ => null,
    };
  }

  String? visibleErrorOf(AgentChatElicitationSchemaField field) =>
      _checked.contains(field.key) ? errorOf(field) : null;

  bool get isValid => fields.every((field) => errorOf(field) == null);

  /// The typed values to send: every boolean, the picked choices, a typed
  /// companion answer, and the other fields that hold anything.
  Map<String, Object?> content() {
    final content = <String, Object?>{};
    for (final field in fields) {
      if (field.type == .boolean) {
        content[field.key] = flagOf(field);
        continue;
      }
      if (field.isChoice) {
        final picked = <String>[
          for (final choice in field.choices)
            if (isPicked(field, choice.value)) choice.value,
        ];
        if (field.type == .multiChoice && picked.isNotEmpty) {
          content[field.key] = picked;
        } else if (picked.isNotEmpty) {
          content[field.key] = picked.single;
        }
        final typed = textOf(field)?.text.trim() ?? '';
        if (field.companion case final companion? when typed.isNotEmpty) {
          content[companion] = typed;
        }
        continue;
      }
      final raw = _text[field.key]?.text ?? '';
      final text = raw.trim();
      if (text.isEmpty) continue;
      content[field.key] = switch (field.type) {
        .integer => int.parse(text),
        .number => double.parse(text),
        _ => raw,
      };
    }
    return content;
  }

  void dispose() {
    for (final controller in _text.values) {
      controller.dispose();
    }
  }
}

/// The fields of [form]: a text field per string, number or integer field,
/// a checkbox per boolean one and per choice, each with its description
/// below it. A choice with a typed companion offers an Other field.
class const AgentChatElicitationFields({
  super.key,
  required final AgentChatElicitationForm form,
  required final bool enabled,
  required final VoidCallback onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space12,
      children: <Widget>[
        for (final field in form.fields) _buildField(theme, field),
      ],
    );
  }

  Widget _buildField(ThemeData theme, AgentChatElicitationSchemaField field) {
    final control = field.isChoice
        ? _buildChoices(theme, field)
        : field.type == .boolean
        ? Align(
            alignment: Alignment.centerLeft,
            child: AleraCheckbox(
              value: form.flagOf(field),
              label: field.label,
              enabled: enabled,
              onChanged: (value) {
                form.setFlag(field, value);
                onChanged();
              },
            ),
          )
        : AleraTextField(
            controller: form.textOf(field),
            labelText: field.isRequired ? '${field.label} *' : field.label,
            errorText: form.visibleErrorOf(field),
            keyboardType: switch (field.type) {
              .integer => const TextInputType.numberWithOptions(signed: true),
              .number => const TextInputType.numberWithOptions(
                signed: true,
                decimal: true,
              ),
              _ => TextInputType.text,
            },
            enabled: enabled,
            onChanged: (_) {
              form.markEdited(field);
              onChanged();
            },
          );
    final helper = field.helper;
    if (helper == null) return control;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space4,
      children: <Widget>[
        control,
        Text(
          helper,
          style: theme.textTheme.bodySmall?.copyWith(
            color: AleraTokens.foregroundMuted,
          ),
        ),
      ],
    );
  }

  Widget _buildChoices(ThemeData theme, AgentChatElicitationSchemaField field) {
    final typed = form.textOf(field);
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .start,
      spacing: AleraTokens.space4,
      children: <Widget>[
        Text(
          field.isRequired ? '${field.label} *' : field.label,
          style: theme.textTheme.bodyMedium,
        ),
        for (final choice in field.choices)
          AleraCheckbox(
            value: form.isPicked(field, choice.value),
            label: choice.label,
            enabled: enabled,
            onChanged: (value) {
              form.pick(field, choice.value, value);
              onChanged();
            },
          ),
        if (typed != null)
          AleraTextField(
            controller: typed,
            labelText: 'Other',
            enabled: enabled,
            onChanged: (_) {
              form.markEdited(field);
              onChanged();
            },
          ),
        if (form.visibleErrorOf(field) case final error?)
          Text(
            error,
            style: theme.textTheme.bodySmall?.copyWith(
              color: AleraTokens.error,
            ),
          ),
      ],
    );
  }
}
