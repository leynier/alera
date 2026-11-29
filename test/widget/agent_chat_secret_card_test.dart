import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_secret_card.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

const _value = 'synthetic-test-value';

final _request = AgentChatRequest.fromJson(<String, Object?>{
  'requestId': 'request-1',
  'kind': 'secret_input',
  'title': 'Deploy token',
  'detail': 'To deploy the preview.',
  'masked': true,
  'questions': <Object?>[
    <String, Object?>{'id': 'value', 'placeholder': 'ghp_...'},
  ],
});

final _fieldsRequest = AgentChatRequest.fromJson(<String, Object?>{
  'requestId': 'request-2',
  'kind': 'secret_input',
  'title': 'Staging login',
  'masked': true,
  'questions': <Object?>[
    <String, Object?>{
      'id': 'user',
      'header': 'User',
      'masked': false,
      'url': 'https://staging.example.com/login',
    },
    <String, Object?>{'id': 'pass', 'header': 'Password', 'masked': true},
  ],
});

Widget _host(
  ValueChanged<AgentChatSecretResponse> onProvide, {
  bool enabled = true,
  AgentChatRequest? request,
  ValueChanged<String>? onOpenUrl,
}) => MaterialApp(
  theme: buildAleraDarkTheme(),
  home: Scaffold(
    body: AgentChatSecretCard(
      request: request ?? _request,
      responding: false,
      enabled: enabled,
      onProvide: onProvide,
      onOpenUrl: onOpenUrl,
    ),
  ),
);

void main() {
  testWidgets('saves a masked value once and clears the field', (tester) async {
    final provided = <AgentChatSecretResponse>[];
    await tester.pumpWidget(_host(provided.add));
    expect(find.text('Deploy token'), findsOneWidget);
    expect(find.text('To deploy the preview.'), findsOneWidget);
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.obscureText, isTrue);
    expect(field.decoration?.hintText, 'ghp_...');
    final save = find.widgetWithText(FilledButton, 'Save Secret');
    expect(tester.widget<FilledButton>(save).onPressed, isNull);

    await tester.enterText(find.byType(TextField), _value);
    await tester.pump();
    await tester.tap(save);
    await tester.pump();
    expect(provided.length, 1);
    expect(provided.single.value == _value, isTrue);
    expect(provided.single.values, isNull);
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller?.text,
      isEmpty,
    );
  });

  testWidgets('declines without a value', (tester) async {
    final provided = <AgentChatSecretResponse>[];
    await tester.pumpWidget(_host(provided.add));
    await tester.tap(find.widgetWithText(TextButton, 'Decline'));
    await tester.pump();
    expect(provided.single.declines, isTrue);
  });

  testWidgets('offers nothing while the chat is offline', (tester) async {
    await tester.pumpWidget(_host((_) {}, enabled: false));
    expect(
      tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Decline'))
          .onPressed,
      isNull,
    );
  });

  testWidgets('the eye reveals the value until it is saved', (tester) async {
    await tester.pumpWidget(_host((_) {}));
    TextField field() => tester.widget<TextField>(find.byType(TextField));
    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-secret-visibility')),
    );
    await tester.pump();
    expect(field().obscureText, isFalse);
    await tester.enterText(find.byType(TextField), _value);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Save Secret'));
    await tester.pump();
    expect(field().obscureText, isTrue);
  });

  testWidgets('a multi-value card asks every field and answers by name', (
    tester,
  ) async {
    final provided = <AgentChatSecretResponse>[];
    final opened = <String>[];
    await tester.pumpWidget(
      _host(provided.add, request: _fieldsRequest, onOpenUrl: opened.add),
    );
    final fields = find.byType(TextField);
    expect(fields, findsNWidgets(2));
    expect(tester.widget<TextField>(fields.first).obscureText, isFalse);
    expect(tester.widget<TextField>(fields.last).obscureText, isTrue);
    expect(find.text('User'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey<String>('agent-chat-secret-url')),
    );
    expect(opened, <String>['https://staging.example.com/login']);

    final save = find.widgetWithText(FilledButton, 'Save Secret');
    await tester.enterText(fields.first, 'synthetic-user');
    await tester.pump();
    expect(tester.widget<FilledButton>(save).onPressed, isNull);
    await tester.enterText(fields.last, _value);
    await tester.pump();
    await tester.tap(save);
    await tester.pump();
    expect(provided.single.value, isNull);
    expect(provided.single.values?.keys, <String>['user', 'pass']);
    expect(provided.single.values?['pass'] == _value, isTrue);
    for (final field in tester.widgetList<TextField>(fields)) {
      expect(field.controller?.text, isEmpty);
    }
  });
}
