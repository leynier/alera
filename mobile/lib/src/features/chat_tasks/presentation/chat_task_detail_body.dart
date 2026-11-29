import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_notice.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_key_value_row.dart';
import 'package:alera_mobile/src/design_system/layout/alera_section_header.dart';
import 'package:alera_mobile/src/features/chat_tasks/presentation/chat_task_request_card.dart';
import 'package:alera_mobile/src/features/chat_tasks/presentation/chat_task_tiles.dart';
import 'package:material_ui/material_ui.dart';

/// What a person can do with a task. A null callback hides its action.
class const ChatTaskDetailCallbacks({
  final VoidCallback? onOpenChat,
  final VoidCallback? onOpenWorkspace,
  final VoidCallback? onOpenParentChat,
  final VoidCallback? onWait,
  final VoidCallback? onFollowUp,
  final VoidCallback? onCancel,
  final void Function(
    AgentChatTaskRequest request,
    AgentChatApprovalDecision decision,
  )?
  onDecision,
});

/// One task on the phone: the same facts and actions as the desktop detail.
/// Presentational, so it previews without a runtime.
class const ChatTaskDetailBody({
  super.key,
  required final AgentChatTask task,
  required final DateTime now,
  required final String place,
  required final ChatTaskDetailCallbacks callbacks,
  final List<AgentChatTaskRequest> requests = const <AgentChatTaskRequest>[],
  final bool busy = false,
  final bool waiting = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: AleraTokens.foregroundMuted,
    );
    final attention = agentChatTaskAttentionLabel(task);
    final result = task.result;
    final failure = task.failure;
    final agent = chatTaskAgentLabel(task);
    return ListView(
      padding: AleraTokens.contentPadding,
      children: <Widget>[
        Row(
          crossAxisAlignment: .start,
          children: <Widget>[
            Expanded(
              child: SelectableText(
                task.displayTitle,
                style: theme.textTheme.titleMedium,
              ),
            ),
            const SizedBox(width: AleraTokens.spaceSm),
            ChatTaskStatusBadge(status: task.status),
          ],
        ),
        const SizedBox(height: AleraTokens.spaceXs),
        Text(
          <String>[
            agentChatTaskKindLabel(task.kind),
            ?task.role,
            agentChatTaskAgeLabel(task.updatedAt, now),
          ].join(' · '),
          style: muted,
        ),
        if (attention != null) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceMd),
          AleraNotice(message: attention, icon: AleraIcons.warning),
        ],
        const SizedBox(height: AleraTokens.spaceMd),
        _Actions(
          task: task,
          callbacks: callbacks,
          busy: busy,
          waiting: waiting,
        ),
        const SizedBox(height: AleraTokens.spaceLg),
        const AleraSectionHeader(label: 'Details'),
        AleraKeyValueRow(
          label: 'Target',
          value: agentChatTaskTargetLabel(task.target),
        ),
        AleraKeyValueRow(label: 'Where', value: place),
        AleraKeyValueRow(
          label: 'Agent',
          value: agent.isEmpty ? 'The target chat keeps its agent' : agent,
        ),
        if (task.runtimeMode case final mode?)
          AleraKeyValueRow(
            label: 'Runtime Mode',
            value: agentChatRuntimeModeLabel(mode),
          ),
        if (task.parentChatId case final parent?)
          AleraKeyValueRow(
            label: 'Parent Chat',
            value: task.labels.parentChatTitle ?? parent,
            trailing: callbacks.onOpenParentChat == null
                ? null
                : TextButton(
                    onPressed: callbacks.onOpenParentChat,
                    child: const Text('Open'),
                  ),
          ),
        AleraKeyValueRow(
          label: 'Started By',
          value: agentChatTaskActorLabel(task.actor),
        ),
        if (task.status.settled && !task.ownedByPerson)
          AleraKeyValueRow(
            label: 'Result Delivery',
            value: agentChatTaskDeliveryLabel(task.delivery),
          ),
        AleraKeyValueRow(label: 'Task ID', value: task.id, monospace: true),
        if (task.brief case final brief?) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceLg),
          const AleraSectionHeader(label: 'Task'),
          SelectableText(brief, style: theme.textTheme.bodyMedium),
        ],
        if (requests.isNotEmpty) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceLg),
          const AleraSectionHeader(label: 'Waiting For Input'),
          for (final request in requests)
            ChatTaskRequestCard(
              request: request,
              enabled: !busy,
              onDecision: callbacks.onDecision,
              onAnswerInChat: callbacks.onOpenChat,
            ),
        ],
        if (failure != null) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceLg),
          AleraNotice(
            message: failure.message.trim().isEmpty
                ? 'The task failed without a message.'
                : failure.message,
            icon: AleraIcons.loadFailed,
          ),
        ],
        if (result != null) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceLg),
          const AleraSectionHeader(label: 'Result'),
          SelectableText(
            result.text.trim().isEmpty
                ? 'The agent finished without a final message.'
                : result.text,
            key: const ValueKey<String>('chatTaskResult'),
            style: theme.textTheme.bodyMedium,
          ),
          if (result.truncated) ...<Widget>[
            const SizedBox(height: AleraTokens.spaceSm),
            Text(
              'The result was shortened. Open the chat for the full answer.',
              style: muted,
            ),
          ],
        ],
        if (task.outputText case final output?) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceLg),
          const AleraSectionHeader(label: 'Output'),
          SelectableText(
            output,
            key: const ValueKey<String>('chatTaskOutput'),
            style: theme.textTheme.bodySmall?.copyWith(
              fontFamily: AleraTokens.monoFontFamily,
            ),
          ),
        ],
      ],
    );
  }
}

class const _Actions({
  required final AgentChatTask task,
  required final ChatTaskDetailCallbacks callbacks,
  required final bool busy,
  required final bool waiting,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Wrap(
    spacing: AleraTokens.spaceSm,
    runSpacing: AleraTokens.spaceSm,
    children: <Widget>[
      FilledButton.icon(
        key: const ValueKey<String>('chatTaskOpenChat'),
        onPressed: callbacks.onOpenChat,
        icon: const Icon(AleraIcons.agent),
        label: const Text('Open Chat'),
      ),
      OutlinedButton.icon(
        key: const ValueKey<String>('chatTaskOpenWorkspace'),
        onPressed: callbacks.onOpenWorkspace,
        icon: const Icon(AleraIcons.workspaceMain),
        label: const Text('Open Workspace'),
      ),
      // Waiting blocks for up to the runtime's maximum and is rarely what a
      // person wants, so it sits behind the overflow.
      if (!task.status.settled && callbacks.onWait != null)
        waiting
            ? const OutlinedButton(
                key: ValueKey<String>('chatTaskWaiting'),
                onPressed: null,
                child: Text('Waiting…'),
              )
            : PopupMenuButton<VoidCallback>(
                key: const ValueKey<String>('chatTaskMoreActions'),
                tooltip: 'More Task Actions',
                enabled: !busy,
                icon: const Icon(AleraIcons.more),
                onSelected: (action) => action(),
                itemBuilder: (_) => <PopupMenuEntry<VoidCallback>>[
                  PopupMenuItem<VoidCallback>(
                    key: const ValueKey<String>('chatTaskWait'),
                    value: callbacks.onWait,
                    child: const Text('Wait For Result'),
                  ),
                ],
              ),
      if (task.status.settled && callbacks.onFollowUp != null)
        OutlinedButton.icon(
          key: const ValueKey<String>('chatTaskFollowUp'),
          onPressed: busy ? null : callbacks.onFollowUp,
          icon: const Icon(AleraIcons.send),
          label: const Text('Send Follow-Up'),
        ),
      if (task.status.cancellable)
        TextButton.icon(
          key: const ValueKey<String>('chatTaskCancel'),
          onPressed: busy ? null : callbacks.onCancel,
          style: TextButton.styleFrom(foregroundColor: AleraTokens.error),
          icon: const Icon(AleraIcons.stop),
          label: const Text('Cancel Task'),
        ),
    ],
  );
}
