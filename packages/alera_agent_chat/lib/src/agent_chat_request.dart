import 'package:alera_agent_chat/src/agent_chat_elicitation_schema.dart';
import 'package:alera_agent_chat/src/agent_chat_json.dart';
import 'package:alera_agent_chat/src/agent_chat_modes.dart';

class const AgentChatQuestionOption({
  required final String label,
  final String description = '',
  final String? value,

  /// Markdown the provider shows beside the option, such as a proposed
  /// change, kept verbatim; null when it sent none or only whitespace.
  final String? preview,
}) {
  factory fromJson(Object? json) {
    if (json is String) return AgentChatQuestionOption(label: json);
    final map = agentChatJsonMap(json);
    return AgentChatQuestionOption(
      label: agentChatJsonText(map['label']),
      description: agentChatJsonText(map['description']),
      value: agentChatJsonString(map['value']),
      preview: agentChatJsonString(map['preview']),
    );
  }

  /// What an answer carries for this option: the provider's value when it
  /// gave one, otherwise the label it showed.
  String get answerValue => value ?? label;
}

class const AgentChatQuestion({
  required final String id,
  required final String question,
  final String header = '',
  final List<AgentChatQuestionOption> options =
      const <AgentChatQuestionOption>[],
  final bool allowCustomAnswer = false,
  final String? initialAnswer,
  final bool multiSelect = false,
  final bool secret = false,

  /// A secret card's field hides what is typed (`secret_input`); false
  /// shows it, such as an email.
  final bool masked = false,

  /// A secret card field's hint, when the agent gave one.
  final String? placeholder,

  /// The provider needs a choice; a multi-select question that is not
  /// required can be answered with nothing checked.
  final bool required = false,

  /// The provider said the question may be left blank (`required: false`).
  final bool optional = false,
}) {
  factory fromJson(Object? value, {int index = 0}) {
    final json = agentChatJsonMap(value);
    final options = <AgentChatQuestionOption>[
      for (final option in agentChatJsonList(json['options']))
        AgentChatQuestionOption.fromJson(option),
    ];
    return AgentChatQuestion(
      id: agentChatJsonString(json['id']) ?? 'question-$index',
      header: agentChatJsonText(json['header']),
      question:
          agentChatJsonString(json['question']) ??
          agentChatJsonString(json['header']) ??
          'The agent asked a question.',
      options: options,
      // A question without options can only be answered in free text.
      allowCustomAnswer:
          agentChatJsonBool(json['allowCustomAnswer']) || options.isEmpty,
      initialAnswer: agentChatJsonString(json['initialAnswer']),
      multiSelect: agentChatJsonBool(json['multiSelect']),
      secret: agentChatJsonBool(json['secret']),
      masked: agentChatJsonBool(json['masked']),
      placeholder: agentChatJsonString(json['placeholder']),
      required: agentChatJsonBool(json['required']),
      optional: json['required'] == false,
    );
  }

  /// Whether no answer is an answer: nothing checked in a multi-select
  /// ("none of these"), or a question the provider marked optional.
  bool get acceptsEmptyAnswer => optional || (multiSelect && !required);
}

/// How both apps present an MCP elicitation, so they offer the same answers.
enum AgentChatElicitationShape {
  /// Fields the person fills in before accepting.
  form,

  /// A link the person opens; accepting sends no content.
  link,

  /// A form without fields: accepting confirms with empty content.
  confirmation,

  /// A form the apps cannot render: it can only be declined or cancelled.
  unsupported,
}

class const AgentChatElicitation({
  required final String mode,
  final String message = '',
  final AgentChatJson schema = const <String, Object?>{},
  final String? url,
}) {
  factory fromJson(Object? value) {
    final json = agentChatJsonMap(value);
    return AgentChatElicitation(
      mode: agentChatJsonText(json['mode']),
      message: agentChatJsonText(json['message']),
      schema: agentChatJsonMap(json['schema']),
      url: agentChatJsonString(json['url']),
    );
  }

  AgentChatJson get properties => agentChatJsonMap(schema['properties']);

  Set<String> get requiredFields =>
      agentChatJsonStringList(schema['required']).toSet();

  /// The form's fields, or null when one has a shape the apps cannot
  /// render: flat string, number, integer and boolean fields, choices and
  /// arrays of choices, each choice with an optional typed companion.
  List<AgentChatElicitationSchemaField>? get fields =>
      AgentChatElicitationSchemaField.parseAll(properties, requiredFields);

  /// Forms the apps render; anything richer is declined or cancelled.
  bool get hasSupportedForm => properties.isNotEmpty && fields != null;

  /// What the person can do with it. Accept is offered for every shape but
  /// [AgentChatElicitationShape.unsupported], since accepting a form nobody
  /// filled in would send the server nothing it asked for.
  AgentChatElicitationShape get shape {
    if (url != null) return .link;
    if (agentChatWireToken(mode) == 'url') return .unsupported;
    if (hasSupportedForm) return .form;
    return properties.isEmpty ? .confirmation : .unsupported;
  }
}

/// Why a session with full access still asked for approval.
enum AgentChatFullAccessOverride(this.wire) {
  /// A user-configured ask rule matched.
  askRule('ask_rule'),

  /// The provider's own safety check asked.
  providerCheck('provider_check');

  final String wire;

  static AgentChatFullAccessOverride? tryParse(Object? value) {
    for (final override in values) {
      if (override.wire == value) return override;
    }
    return null;
  }
}

/// Something the agent is waiting on: an approval, answers to questions, or
/// an MCP server form. [id] is the runtime's request id, which is what a
/// response must name; the provider's native id never reaches the client.
class const AgentChatRequest({
  required final String id,
  required final AgentChatRequestKind kind,
  required final DateTime createdAt,
  final String? turnId,
  final String? itemId,
  final String? title,
  final String? detail,
  final String? command,
  final String? cwd,
  final String? path,
  final List<AgentChatQuestion> questions = const <AgentChatQuestion>[],
  final List<AgentChatApprovalDecision> decisions =
      const <AgentChatApprovalDecision>[],
  final AgentChatElicitation? elicitation,
  final DateTime? expiresAt,
  final AgentChatJson payload = const <String, Object?>{},
  final bool supportsFeedback = false,
  final AgentChatFullAccessOverride? fullAccessOverride,

  /// The provider that asked is gone (the runtime restarted), so the answer
  /// reaches the agent as a new message (`answerBy: message`).
  final bool answerByMessage = false,

  /// The card takes a masked value (`secret_input`).
  final bool masked = false,

  /// The secret card's field hint, when the agent gave one.
  final String? placeholder,

  /// A secret card's sign-in or setup page (http or https), shown as a
  /// button.
  final String? url,
}) {
  factory fromJson(Object? value) {
    final json = agentChatJsonMap(value);
    final id = agentChatJsonString(json['requestId'] ?? json['id']);
    if (id == null) {
      throw const FormatException('Agent chat request has no requestId.');
    }
    final questions = agentChatJsonList(json['questions']);
    final elicitation = json['elicitation'];
    return AgentChatRequest(
      id: id,
      kind: AgentChatRequestKind.fromJson(json['kind']),
      createdAt:
          agentChatJsonDate(json['createdAt']) ??
          DateTime.fromMillisecondsSinceEpoch(0, isUtc: true),
      turnId: agentChatJsonString(json['turnId']),
      itemId: agentChatJsonString(json['itemId']),
      title: agentChatJsonString(json['title']),
      detail: agentChatJsonString(json['detail']),
      command: agentChatJsonString(json['command']),
      cwd: agentChatJsonString(json['cwd']),
      path: agentChatJsonString(json['path']),
      questions: <AgentChatQuestion>[
        for (var index = 0; index < questions.length; index += 1)
          AgentChatQuestion.fromJson(questions[index], index: index),
      ],
      decisions: <AgentChatApprovalDecision>[
        for (final decision in agentChatJsonList(json['decisions']))
          ?AgentChatApprovalDecision.tryParse(decision),
      ],
      elicitation: elicitation is Map
          ? AgentChatElicitation.fromJson(elicitation)
          : null,
      expiresAt: agentChatJsonDate(json['expiresAt']),
      payload: agentChatJsonMap(json['payload']),
      supportsFeedback: agentChatJsonBool(json['supportsFeedback']),
      fullAccessOverride: AgentChatFullAccessOverride.tryParse(
        json['fullAccessOverride'],
      ),
      answerByMessage: agentChatJsonString(json['answerBy']) == 'message',
      masked: agentChatJsonBool(json['masked']),
      placeholder: questions.isEmpty
          ? null
          : agentChatJsonString(
              agentChatJsonMap(questions.first)['placeholder'],
            ),
      url: questions.isEmpty
          ? null
          : _webUrl(
              agentChatJsonString(agentChatJsonMap(questions.first)['url']),
            ),
    );
  }

  bool get isQuestion => kind.isUserInput && questions.isNotEmpty;

  bool get isApproval => kind.isApproval;

  bool get isElicitation => kind.isElicitation;

  /// A secret card, answered through `agentChat.secret.provide`.
  bool get isSecret => kind.isSecretInput;

  /// The named values of a multi-value secret card, answered by name; empty
  /// for a card that asks one value.
  List<AgentChatQuestion> get secretFields =>
      !isSecret ||
          questions.isEmpty ||
          (questions.length == 1 && questions.first.id == 'value')
      ? const <AgentChatQuestion>[]
      : questions;

  /// Decisions offered by the runtime. An approval that names none still lets
  /// the user allow or decline, which every approval-capable provider honors.
  List<AgentChatApprovalDecision> get offeredDecisions => decisions.isNotEmpty
      ? decisions
      : const <AgentChatApprovalDecision>[
          AgentChatApprovalDecision.accept,
          AgentChatApprovalDecision.decline,
        ];
}

String? _webUrl(String? url) {
  final scheme = Uri.tryParse(url ?? '')?.scheme.toLowerCase();
  return scheme == 'https' || scheme == 'http' ? url : null;
}
