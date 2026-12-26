import 'dart:convert';

import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_settings_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/domain/mobile_ai_dictation_settings.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _speech = MethodChannel('plugin.csdcorp.com/speech_to_text');

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  late List<String> speechCalls;

  Future<void> fromPlatform(String method, String argument) =>
      messenger.handlePlatformMessage(
        _speech.name,
        _speech.codec.encodeMethodCall(MethodCall(method, argument)),
        (_) {},
      );

  setUp(() {
    speechCalls = <String>[];
    messenger.setMockMethodCallHandler(_speech, (call) async {
      speechCalls.add(call.method);
      return switch (call.method) {
        'initialize' || 'listen' => true,
        _ => null,
      };
    });
    for (final name in <String>[
      'com.ryanheise.audio_session',
      'com.ryanheise.android_audio_manager',
      'com.ryanheise.av_audio_session',
    ]) {
      messenger.setMockMethodCallHandler(
        MethodChannel(name),
        (_) async => null,
      );
    }
  });

  test('every system session restarts and reports its own errors', () async {
    final container = ProviderContainer(
      overrides: [
        mobileAiDictationSettingsControllerProvider.overrideWith(
          _SystemRecognitionSettings.new,
        ),
      ],
    );
    addTearDown(container.dispose);
    final provider = mobileAiDictationControllerProvider('host', 'target');
    container.listen(provider, (_, _) {});
    final controller = container.read(provider.notifier);

    int listens() => speechCalls.where((call) => call == 'listen').length;

    for (var session = 1; session <= 2; session += 1) {
      await controller.start(onText: (_) {});
      expect(container.read(provider).stage, MobileAiDictationStage.recording);
      final before = listens();

      await fromPlatform('notifyStatus', 'notListening');
      await Future.pause(const Duration(milliseconds: 200));
      expect(
        listens(),
        before + 1,
        reason: 'session $session must listen again after a pause',
      );

      await fromPlatform(
        'notifyError',
        jsonEncode(<String, Object?>{
          'errorMsg': 'error_audio',
          'permanent': false,
        }),
      );
      final state = container.read(provider);
      expect(
        state.warning,
        contains('error_audio'),
        reason: 'session $session must show its error',
      );
      expect(state.stage, MobileAiDictationStage.idle);
    }
  });
}

class _SystemRecognitionSettings extends MobileAiDictationSettingsController {
  @override
  Future<MobileAiDictationSettings> build() async =>
      const MobileAiDictationSettings(
        enabled: true,
        location: .thisDevice,
        engine: .systemRecognition,
        systemRecognitionConsentVersion: 1,
      );
}
