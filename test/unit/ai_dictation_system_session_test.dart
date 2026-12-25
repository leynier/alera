import 'package:alera/src/features/ai_dictation/application/ai_dictation_service.dart';
import 'package:alera/src/features/ai_dictation/application/ai_dictation_target_registry.dart';
import 'package:alera/src/features/ai_dictation/domain/ai_dictation_provider.dart';
import 'package:alera/src/features/ai_dictation/domain/ai_dictation_settings.dart';
import 'package:alera/src/features/ai_dictation/infra/ai_dictation_model_store.dart';
import 'package:alera/src/features/ai_dictation/infra/runtime_ai_dictation_speech_processor.dart';
import 'package:alera/src/features/ai_dictation/infra/system_ai_dictation_recognizer.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  late _ScriptedRecognizer recognizer;
  late TextEditingController controller;
  late FocusNode focusNode;
  late AiDictationService service;
  late String targetId;

  setUp(() {
    recognizer = _ScriptedRecognizer();
    controller = TextEditingController();
    focusNode = FocusNode();
    final targets = AiDictationTargetRegistry();
    targetId = targets.register(controller: controller, focusNode: focusNode);
    service = AiDictationService(
      settings: () => const AiDictationSettings(
        enabled: true,
        transcriptionEngine: .systemRecognition,
        systemRecognitionConsentVersion: 1,
      ),
      targets: targets,
      provider: _UnusedProvider(),
      remoteProvider: _UnusedProvider(),
      modelStore: _UnusedModelStore(),
      speechProcessor: _UnusedSpeechProcessor(),
      systemRecognizer: recognizer,
    );
  });

  tearDown(() {
    service.dispose();
    controller.dispose();
    focusNode.dispose();
  });

  test('every system dictation session inserts its own text', () async {
    for (final text in <String>['first ', 'second ', 'third']) {
      await service.start(targetId);
      recognizer.text = text;
      final result = await service.stop();
      expect(result?.text, text.trim());
      expect(service.stage, AiDictationStage.idle);
    }
    expect(controller.text, 'firstsecondthird');
  });

  test('stop inserts nothing twice after the recognizer finished', () async {
    await service.start(targetId);
    recognizer
      ..text = 'hello'
      ..finishDuringStop = true;

    final result = await service.stop();

    expect(result?.text, 'hello');
    expect(controller.text, 'hello');
    expect(service.stage, AiDictationStage.idle);
  });

  test('a session the recognizer ended leaves the next one usable', () async {
    await service.start(targetId);
    recognizer.finish('one');
    await pumpEventQueue();
    expect(controller.text, 'one');
    expect(service.stage, AiDictationStage.idle);

    await service.start(targetId);
    recognizer.finish('two');
    await pumpEventQueue();
    expect(controller.text, 'onetwo');
    expect(service.stage, AiDictationStage.idle);
  });
}

class _ScriptedRecognizer extends Fake implements SystemAiDictationRecognizer {
  String text = '';
  bool finishDuringStop = false;
  void Function(String text)? _onFinal;

  @override
  Future<void> start({
    required String? localeId,
    required bool onDevice,
    required void Function(String text) onFinal,
    required void Function(Object error) onError,
  }) async {
    _onFinal = onFinal;
  }

  void finish(String value) => _onFinal!(value);

  @override
  Future<String> stop() async {
    if (finishDuringStop) {
      finish(text);
      await pumpEventQueue();
    }
    return text;
  }
}

class _UnusedProvider extends Fake implements AiDictationProvider {}

class _UnusedModelStore extends Fake implements AiDictationModelStore {}

class _UnusedSpeechProcessor extends Fake
    implements AiDictationSpeechProcessor {}
