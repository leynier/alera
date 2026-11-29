import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_title_jobs.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

AgentChatChange _change({
  String chatId = 'chat-1',
  String? title,
  Map<String, Object?>? generation,
}) => AgentChatChange.fromJson(<String, Object?>{
  'chatId': chatId,
  'workspaceId': 'ws-1',
  'cursor': 1,
  'delta': <String, Object?>{
    'title': ?title,
    if (generation != null) 'titleGeneration': generation,
  },
});

const Map<String, Object?> _running = <String, Object?>{
  'status': 'generating',
  'mode': 'regenerate',
};
const Map<String, Object?> _idle = <String, Object?>{'status': 'idle'};

void main() {
  late ProviderContainer container;
  late List<String> toasts;

  setUp(() {
    final runtime = SocketTerminalHostClient(
      applicationSupportDirectory: () =>
          Future.error(StateError('Offline test runtime')),
    );
    container = ProviderContainer(
      overrides: [runtimeHostClientProvider.overrideWithValue(runtime)],
    );
    addTearDown(container.dispose);
    addTearDown(runtime.dispose);
    toasts = <String>[];
    final subscription = AleraToast.stream.listen(
      (toast) => toasts.add(toast.message),
    );
    addTearDown(subscription.cancel);
  });

  AgentChatTitleJobs jobs() =>
      container.read(agentChatTitleJobsProvider('ws-1').notifier);
  Set<String> running() => container.read(agentChatTitleJobsProvider('ws-1'));

  test('a running job glimmers until it ends', () {
    jobs().apply(_change(generation: _running));
    expect(running(), <String>{'chat-1'});
    jobs().apply(_change(generation: _idle));
    expect(running(), isEmpty);
  });

  test('a regeneration asked for here reports its new title', () async {
    jobs()
      ..expect('chat-1', before: 'Old')
      ..apply(_change(generation: _running))
      ..apply(_change(title: 'New name'))
      ..apply(_change(generation: _idle));
    await pumpEventQueue();
    expect(toasts, <String>['Renamed to “New name”.']);
  });

  test('an unchanged or failed regeneration says so', () async {
    jobs()
      ..expect('chat-1', before: 'Same')
      ..apply(_change(generation: _running))
      ..apply(_change(title: 'Same', generation: _idle))
      ..expect('chat-1')
      ..apply(_change(generation: _running))
      ..apply(
        _change(
          generation: <String, Object?>{
            'status': 'failed',
            'errorMessage': 'no model',
          },
        ),
      );
    await pumpEventQueue();
    expect(toasts, <String>[
      'The title stayed the same.',
      'Could not regenerate the title: no model',
    ]);
  });

  test('jobs nobody here asked for stay quiet', () async {
    jobs()
      ..apply(_change(generation: _running))
      ..apply(_change(title: 'Auto', generation: _idle));
    await pumpEventQueue();
    expect(toasts, isEmpty);
  });
}
