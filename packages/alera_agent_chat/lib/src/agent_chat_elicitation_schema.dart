import 'package:alera_agent_chat/src/agent_chat_json.dart';

/// What a field of an MCP form asks for (T3 Code f016a16b39, 1e6a251871).
enum AgentChatElicitationFieldType {
  text,
  integer,
  number,
  boolean,

  /// One of the field's [AgentChatElicitationChoice]s.
  choice,

  /// Any of them: an array whose items are choices.
  multiChoice,
}

/// One value an MCP form field offers: an `enum` entry (named by
/// `enumNames`) or a `oneOf`/`anyOf` entry with a `const`.
class const AgentChatElicitationChoice({
  required final String value,
  required final String label,
  final String? description,
});

/// A field of an MCP form, read from its JSON schema property. A
/// `<key>_other` or `<key>__other` string next to a choice field is that
/// field's [companion]: the answer typed when no choice fits.
class const AgentChatElicitationSchemaField({
  required final String key,
  required final String label,
  required final AgentChatElicitationFieldType type,
  required final bool isRequired,
  final String? helper,
  final Object? initial,
  final List<AgentChatElicitationChoice> choices =
      const <AgentChatElicitationChoice>[],
  final String? companion,
}) {
  /// The form's fields in schema order, companions folded into their
  /// choice field, or null when a field has a shape the apps cannot render.
  static List<AgentChatElicitationSchemaField>? parseAll(
    AgentChatJson properties,
    Set<String> required,
  ) {
    final companions = <String>{
      for (final key in properties.keys)
        if (_companionBase(properties, key) != null) key,
    };
    final fields = <AgentChatElicitationSchemaField>[];
    for (final MapEntry(:key, :value) in properties.entries) {
      if (companions.contains(key)) continue;
      final json = agentChatJsonMap(value);
      final type = _type(json);
      if (type == null) return null;
      fields.add(
        AgentChatElicitationSchemaField(
          key: key,
          label: agentChatJsonString(json['title']) ?? key,
          helper: agentChatJsonString(json['description']),
          type: type,
          isRequired: required.contains(key),
          initial: json['default'],
          choices: _choices(json),
          companion: <String>[
            '${key}__other',
            '${key}_other',
          ].where(companions.contains).firstOrNull,
        ),
      );
    }
    return fields;
  }

  bool get isChoice =>
      type == AgentChatElicitationFieldType.choice ||
      type == AgentChatElicitationFieldType.multiChoice;
}

String? _companionBase(AgentChatJson properties, String key) {
  final base = key.endsWith('__other')
      ? key.substring(0, key.length - 7)
      : key.endsWith('_other')
      ? key.substring(0, key.length - 6)
      : null;
  if (base == null || !properties.containsKey(base)) return null;
  final field = agentChatJsonMap(properties[key]);
  final type = agentChatJsonString(field['type']);
  if (type != null && type != 'string') return null;
  return _choices(agentChatJsonMap(properties[base])).isEmpty ? null : base;
}

AgentChatElicitationFieldType? _type(AgentChatJson field) {
  final type = agentChatJsonString(field['type']);
  final hasChoices = _choices(field).isNotEmpty;
  return switch (type) {
    'array' when hasChoices => AgentChatElicitationFieldType.multiChoice,
    'array' => null,
    _ when hasChoices => AgentChatElicitationFieldType.choice,
    null || 'string' => AgentChatElicitationFieldType.text,
    'integer' => AgentChatElicitationFieldType.integer,
    'number' => AgentChatElicitationFieldType.number,
    'boolean' => AgentChatElicitationFieldType.boolean,
    _ => null,
  };
}

List<AgentChatElicitationChoice> _choices(AgentChatJson field) {
  final source = agentChatJsonString(field['type']) == 'array'
      ? agentChatJsonMap(field['items'])
      : field;
  final values = source['enum'];
  if (values is List) {
    final names = agentChatJsonList(source['enumNames']);
    return <AgentChatElicitationChoice>[
      for (final (index, value) in values.indexed)
        if (value is String)
          AgentChatElicitationChoice(
            value: value,
            label: index < names.length && names[index] is String
                ? names[index]! as String
                : value,
          ),
    ];
  }
  final entries = source['oneOf'] is List ? source['oneOf'] : source['anyOf'];
  return <AgentChatElicitationChoice>[
    for (final entry in agentChatJsonList(entries))
      if (agentChatJsonString(agentChatJsonMap(entry)['const'])
          case final value?)
        AgentChatElicitationChoice(
          value: value,
          label: agentChatJsonString(agentChatJsonMap(entry)['title']) ?? value,
          description: agentChatJsonString(
            agentChatJsonMap(entry)['description'],
          ),
        ),
  ];
}
