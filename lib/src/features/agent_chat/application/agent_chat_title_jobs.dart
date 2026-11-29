import 'dart:async';

import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/agent_chat/infra/runtime_host_agent_chat_transport.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_chat_title_jobs.g.dart';

/// How a title job someone asked for here ended.
sealed class AgentChatTitleOutcome {
  const AgentChatTitleOutcome();
}

final class const AgentChatTitleRenamed(final String title)
    extends AgentChatTitleOutcome;

final class const AgentChatTitleUnchanged() extends AgentChatTitleOutcome;

final class const AgentChatTitleFailed(final String? message)
    extends AgentChatTitleOutcome;

/// The toast text for [outcome].
String agentChatTitleOutcomeMessage(AgentChatTitleOutcome outcome) =>
    switch (outcome) {
      AgentChatTitleRenamed(:final title) => 'Renamed to “$title”.',
      AgentChatTitleUnchanged() => 'The title stayed the same.',
      AgentChatTitleFailed(:final message) =>
        message == null || message.trim().isEmpty
            ? 'Could not regenerate the title.'
            : 'Could not regenerate the title: ${message.trim()}',
    };

/// A regeneration asked for here: the title before it, and the newest title
/// the job reported.
final class _Expected {
  _Expected(this.before);

  final String? before;
  String? latest;
  bool started = false;
}

/// The chats of a workspace whose title job is running, so their tab and
/// sidebar titles glimmer whether or not the chat is open. Fed by the
/// runtime's chat changes; a regeneration started here through [expect]
/// also reports how it ended in a toast.
@Riverpod(keepAlive: true)
class AgentChatTitleJobs extends _$AgentChatTitleJobs {
  final Map<String, _Expected> _expected = <String, _Expected>{};
  final Map<String, Timer> _expiries = <String, Timer>{};

  /// How long a requested job may stay silent before its outcome is no
  /// longer awaited.
  static const Duration expiry = Duration(minutes: 2);

  @override
  Set<String> build(String workspaceId) {
    final transport = RuntimeHostAgentChatTransport(
      ref.watch(runtimeHostClientProvider),
    );
    final subscription = transport.events.listen((event) {
      if (event.name != AgentChatWire.changedEvent ||
          event.payload['workspaceId'] != workspaceId) {
        return;
      }
      try {
        apply(AgentChatChange.fromJson(event.payload));
      } on FormatException {
        // A malformed change says nothing about titles.
      }
    });
    ref.onDispose(() {
      unawaited(subscription.cancel());
      for (final timer in _expiries.values) {
        timer.cancel();
      }
    });
    return const <String>{};
  }

  /// Awaits the outcome of a regeneration of [chatId] asked for here;
  /// [before] is its title now, when known.
  void expect(String chatId, {String? before}) {
    _expected[chatId] = _Expected(before);
    _expiries.remove(chatId)?.cancel();
    _expiries[chatId] = Timer(expiry, () => _forget(chatId));
  }

  /// Stops awaiting [chatId], as when the request itself failed.
  void forget(String chatId) => _forget(chatId);

  void _forget(String chatId) {
    _expected.remove(chatId);
    _expiries.remove(chatId)?.cancel();
  }

  void apply(AgentChatChange change) {
    if (!ref.mounted) return;
    final chatId = change.chatId;
    final expected = _expected[chatId];
    if (change.title case final title?) expected?.latest = title;
    if (!change.hasTitleGeneration) return;
    final generation = change.titleGeneration;
    if (generation?.generating ?? false) {
      expected?.started = true;
      if (!state.contains(chatId)) state = <String>{...state, chatId};
      return;
    }
    if (state.contains(chatId)) {
      state = <String>{...state}..remove(chatId);
    }
    if (expected == null || !expected.started) return;
    _forget(chatId);
    final outcome = generation?.failed ?? false
        ? AgentChatTitleFailed(generation?.errorMessage)
        : switch (expected.latest) {
            final title? when title != expected.before => AgentChatTitleRenamed(
              title,
            ),
            _ => const AgentChatTitleUnchanged(),
          };
    AleraToast.publish(
      message: agentChatTitleOutcomeMessage(outcome),
      tone: outcome is AgentChatTitleFailed ? .error : .info,
    );
  }
}
