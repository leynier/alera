import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

AgentChatElicitation _elicitation(Map<String, Object?> json) =>
    AgentChatElicitation.fromJson(json);

void main() {
  test('every elicitation reads as one shape both apps share', () {
    expect(
      _elicitation(<String, Object?>{
        'mode': 'form',
        'schema': <String, Object?>{
          'type': 'object',
          'properties': <String, Object?>{
            'name': <String, Object?>{'type': 'string'},
            'count': <String, Object?>{'type': 'integer'},
          },
        },
      }).shape,
      AgentChatElicitationShape.form,
    );
    expect(
      _elicitation(<String, Object?>{
        'mode': 'url',
        'url': 'https://example.com/sign-in',
      }).shape,
      AgentChatElicitationShape.link,
    );
    expect(
      _elicitation(<String, Object?>{'mode': 'url'}).shape,
      AgentChatElicitationShape.unsupported,
    );
    expect(
      _elicitation(<String, Object?>{
        'mode': 'form',
        'message': 'Allow the tool?',
        'schema': <String, Object?>{'type': 'object'},
      }).shape,
      AgentChatElicitationShape.confirmation,
    );
    expect(
      _elicitation(<String, Object?>{
        'mode': 'form',
        'schema': <String, Object?>{
          'type': 'object',
          'properties': <String, Object?>{
            'tags': <String, Object?>{'type': 'array'},
          },
        },
      }).shape,
      AgentChatElicitationShape.unsupported,
    );
  });

  test('choices, arrays of choices and companions are a form', () {
    final elicitation = _elicitation(<String, Object?>{
      'mode': 'form',
      'schema': <String, Object?>{
        'type': 'object',
        'required': <Object?>['q1'],
        'properties': <String, Object?>{
          'q1': <String, Object?>{
            'type': 'string',
            'oneOf': <Object?>[
              <String, Object?>{'const': 'yes', 'title': 'Yes'},
            ],
          },
          'q1_other': <String, Object?>{'type': 'string'},
          'tags': <String, Object?>{
            'type': 'array',
            'items': <String, Object?>{
              'enum': <Object?>['a'],
              'enumNames': <Object?>['Alpha'],
            },
          },
        },
      },
    });
    expect(elicitation.shape, AgentChatElicitationShape.form);
    final fields = elicitation.fields!;
    expect(fields.map((field) => field.key), <String>['q1', 'tags']);
    expect(fields.first.type, AgentChatElicitationFieldType.choice);
    expect(fields.first.companion, 'q1_other');
    expect(fields.first.isRequired, isTrue);
    expect(fields.last.type, AgentChatElicitationFieldType.multiChoice);
    expect(fields.last.choices.single.label, 'Alpha');
  });

  test('a question marked not required may be left blank', () {
    final optional = AgentChatQuestion.fromJson(<String, Object?>{
      'id': 'note',
      'question': 'Anything else?',
      'required': false,
    });
    expect(optional.acceptsEmptyAnswer, isTrue);
    final unspecified = AgentChatQuestion.fromJson(<String, Object?>{
      'id': 'name',
      'question': 'Name?',
    });
    expect(unspecified.acceptsEmptyAnswer, isFalse);
    final requiredChoice = AgentChatQuestion.fromJson(<String, Object?>{
      'id': 'tags',
      'question': 'Tags?',
      'multiSelect': true,
      'required': true,
    });
    expect(requiredChoice.acceptsEmptyAnswer, isFalse);
  });
}
