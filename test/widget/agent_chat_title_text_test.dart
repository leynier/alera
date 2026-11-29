import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/feedback/alera_shimmer_text.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_title_jobs.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_title_text.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a chat title glimmers while its title job runs', (tester) async {
    final runtime = SocketTerminalHostClient(
      applicationSupportDirectory: () =>
          Future.error(StateError('Offline test runtime')),
    );
    addTearDown(runtime.dispose);
    final container = ProviderContainer(
      overrides: [runtimeHostClientProvider.overrideWithValue(runtime)],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraDarkTheme(),
          home: const Scaffold(
            body: AgentChatTitleText(
              chat: AgentChatRef(chatId: 'chat-1', workspaceId: 'ws-1'),
              title: 'Fix login',
            ),
          ),
        ),
      ),
    );
    expect(find.byType(AleraShimmerText), findsNothing);

    void generation(String status) => container
        .read(agentChatTitleJobsProvider('ws-1').notifier)
        .apply(
          AgentChatChange.fromJson(<String, Object?>{
            'chatId': 'chat-1',
            'workspaceId': 'ws-1',
            'cursor': 1,
            'delta': <String, Object?>{
              'titleGeneration': <String, Object?>{'status': status},
            },
          }),
        );

    generation('generating');
    await tester.pump();
    expect(find.byType(AleraShimmerText), findsOneWidget);

    generation('idle');
    await tester.pump();
    expect(find.byType(AleraShimmerText), findsNothing);
    expect(find.text('Fix login'), findsOneWidget);
  });
}
