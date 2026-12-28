import 'dart:async';

import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_composer_drafts.dart';
import 'package:alera/src/features/agent_chat/application/agent_chat_providers.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_tab_surface.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/fake_agent_chat_repository.dart';

final class _Lifecycle(final List<String> _ran)
    extends AgentChatLifecycleRepository {
  @override
  Future<bool> supports(String capability) async =>
      capability == AgentChatWire.rewindCapability;

  @override
  Future<AgentChatRewindResult> rewind(
    AgentChatRef chat, {
    required String requestId,
    required String turnId,
  }) async {
    _ran.add('rewind ${chat.chatId}');
    return AgentChatRewindResult(
      snapshot: agentChatSnapshotFixture(),
      prompt: 'Plan it',
    );
  }
}

typedef _ChatQuestion = ({
  String name,
  Future<void> Function(WidgetTester tester) open,
  String answer,
  List<String> runs,
});

final List<_ChatQuestion> _questions = <_ChatQuestion>[
  (
    name: 'Full Access',
    open: (tester) async {
      await _tap(
        tester,
        find.byKey(const ValueKey<String>('agent-chat-runtime-mode-chip')),
      );
      await _tap(tester, find.text('Full Access'));
    },
    answer: agentChatFullAccessConfirm,
    runs: <String>['full-access'],
  ),
  (
    name: 'the approval mode menu',
    open: (tester) => _tap(
      tester,
      find.byKey(const ValueKey<String>('agent-chat-runtime-mode-chip')),
    ),
    answer: 'Accept Edits',
    runs: <String>['auto-accept-edits'],
  ),
  (
    name: 'a rewind',
    open: (tester) async {
      await _tap(tester, find.byTooltip('Turn Actions'));
      await _tap(tester, find.text('Rewind Transcript'));
    },
    answer: 'Rewind',
    runs: <String>['rewind chat-1'],
  ),
];

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await _settle(tester);
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
  await tester.pump(const Duration(milliseconds: 400));
}

void main() {
  for (final question in _questions) {
    group(question.name, () {
      final ran = <String>[];
      final toasts = <String>[];
      late FakeAgentChatRepository repository;
      late AgentChatComposerDrafts drafts;
      late _Lifecycle lifecycle;
      late StreamSubscription<AleraToastData> subscription;

      setUp(() {
        ran.clear();
        toasts.clear();
        drafts = AgentChatComposerDrafts();
        lifecycle = _Lifecycle(ran);
        subscription = AleraToast.stream.listen(
          (toast) => toasts.add(toast.message),
        );
        repository = FakeAgentChatRepository()
          ..providerCatalog = const <AgentChatProviderInstance>[
            AgentChatProviderInstance(
              id: 'codex',
              provider: 'codex',
              label: 'Codex',
              runtimeModes: <AgentChatRuntimeMode>[
                AgentChatRuntimeMode.approvalRequired,
                AgentChatRuntimeMode.autoAcceptEdits,
                AgentChatRuntimeMode.fullAccess,
              ],
              models: <AgentChatModelOption>[
                AgentChatModelOption(id: 'gpt-5', label: 'GPT 5'),
              ],
            ),
          ]
          ..snapshots.add(
            () => agentChatSnapshotFixture(
              turns: const <Map<String, Object?>>[
                <String, Object?>{
                  'turnId': 'turn-1',
                  'status': 'completed',
                  'startedAt': '2026-10-12T10:00:00Z',
                  'completedAt': '2026-10-12T10:01:00Z',
                },
              ],
              items: <Map<String, Object?>>[
                agentChatItemFixture('u1', 'user_message', text: 'Plan it'),
                agentChatItemFixture(
                  'a1',
                  'assistant_message',
                  text: 'Planned',
                ),
              ],
            ),
          );
      });
      tearDown(() => subscription.cancel());

      Future<void> show(
        WidgetTester tester,
        String? chatId, {
        String title = 'Fix the build',
        bool settle = true,
      }) async {
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              agentChatComposerDraftsProvider.overrideWithValue(drafts),
              agentChatRepositoryProvider.overrideWithValue(repository),
              agentChatLifecycleRepositoryProvider.overrideWithValue(lifecycle),
            ],
            child: MaterialApp(
              theme: buildAleraDarkTheme(),
              home: Scaffold(
                body: chatId == null
                    ? const SizedBox.shrink()
                    : _chat(chatId, title),
              ),
            ),
          ),
        );
        if (settle) {
          await _settle(tester);
        }
      }

      final answer = find.text(question.answer);

      List<String> runs() => <String>[
        ...ran,
        for (final (method, input) in repository.calls)
          if (method == 'configure')
            (input! as AgentChatConfiguration).runtimeMode!.wire,
      ];

      Future<void> expectClosedWithoutChanges(WidgetTester tester) async {
        final open = answer.evaluate().isNotEmpty;
        if (open) {
          await _tap(tester, answer.last);
        }
        expect(runs(), isEmpty);
        expect(toasts, isEmpty);
        expect(open, isFalse, reason: 'the question must close by itself');
      }

      testWidgets('changes nothing after another chat is shown', (
        tester,
      ) async {
        await show(tester, 'chat-1');
        await question.open(tester);
        expect(answer, findsWidgets);
        await show(tester, 'chat-2');

        await expectClosedWithoutChanges(tester);
      });

      testWidgets('a click just after it closed leaves the page alone', (
        tester,
      ) async {
        await show(tester, 'chat-1');
        await question.open(tester);
        final center = tester.getCenter(answer.last);
        await show(tester, 'chat-2', settle: false);
        await tester.tapAt(center);
        await _settle(tester);

        expect(find.byType(AgentChatTabSurface), findsOneWidget);
        await expectClosedWithoutChanges(tester);
      });

      testWidgets('changes nothing after the chat leaves the screen', (
        tester,
      ) async {
        await show(tester, 'chat-1');
        await question.open(tester);
        await show(tester, null);

        await expectClosedWithoutChanges(tester);
      });

      testWidgets('still works after a rebuild of the same chat', (
        tester,
      ) async {
        await show(tester, 'chat-1');
        await question.open(tester);
        await show(tester, 'chat-1', title: 'Renamed');
        await _tap(tester, answer.last);

        expect(runs(), question.runs);
      });
    });
  }
}

/// Keyed by its tab, as the workbench does.
Widget _chat(String chatId, String title) => AgentChatTabSurface(
  key: ValueKey<String>(chatId),
  workspace: Workspace(
    id: 'ws-1',
    projectId: 'project',
    name: 'Workspace',
    path: '/workspace',
    createdAt: DateTime.utc(2026),
    updatedAt: DateTime.utc(2026),
    kind: .main,
    status: .active,
  ),
  tab: WorkspaceTabRecord(
    id: 'tab-$chatId',
    workspaceId: 'ws-1',
    title: title,
    kind: WorkspaceTabKind.agentChat,
    createdAt: DateTime.utc(2026),
    updatedAt: DateTime.utc(2026),
    payload: <String, Object?>{'chatId': chatId, 'provider': 'codex'},
  ),
);
