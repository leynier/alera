import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/errors/action_failure_feedback.dart';
import 'package:alera_mobile/src/core/errors/user_facing_error_message.dart';
import 'package:alera_mobile/src/design_system/badges/alera_badge.dart';
import 'package:alera_mobile/src/design_system/chips/alera_chip.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/inbox/application/mobile_inbox_providers.dart';
import 'package:alera_mobile/src/features/inbox/domain/inbox_error_messages.dart';
import 'package:alera_mobile/src/features/inbox/domain/inbox_models.dart';
import 'package:alera_mobile/src/features/inbox/presentation/inbox_labels.dart';
import 'package:alera_mobile/src/features/inbox/presentation/inbox_thread_screen.dart';
import 'package:alera_mobile/src/features/inbox/presentation/load_more_button.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Questions this host's agents were asked from outside a terminal, from the
/// phone, the desktop or the command line, with their replies. The Questions
/// part of Activity.
class const QuestionsSectionBody({super.key, required final String hostId})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final summary = ref.watch(mobileInboxSummaryProvider(hostId)).value;
    final filters = ref.watch(mobileInboxListControllerProvider(hostId));
    final threads = ref.watch(_threadsProvider(filters));
    final all = threads.value?.items ?? const <InboxThread>[];
    final visible = visibleInboxThreads(all, filters);
    final inboxes = inboxAddresses(summary, all);
    return _questionsBody(context, ref, threads, visible, inboxes);
  }

  MobileInboxThreadsProvider _threadsProvider(MobileInboxListState filters) =>
      mobileInboxThreadsProvider(
        hostId,
        inbox: filters.inbox,
        status: filters.status,
      );

  Widget _questionsBody(
    BuildContext context,
    WidgetRef ref,
    AsyncValue<InboxThreadPage> threads,
    List<InboxThread> visible,
    List<String> inboxes,
  ) {
    final filters = ref.watch(mobileInboxListControllerProvider(hostId));
    final controller = ref.read(
      mobileInboxListControllerProvider(hostId).notifier,
    );
    return switch (threads) {
      AsyncValue(value: null, hasError: true, error: UnsupportedError()) =>
        const AleraEmptyState(
          icon: AleraIcons.systemUpdate,
          title: 'Update Required',
          message: 'Update the runtime host, then reconnect. This host cannot provide questions safely.',
        ),
      AsyncValue(value: null, hasError: true, :final error) => AleraEmptyState(
        icon: AleraIcons.inbox,
        title: 'Inbox Unavailable',
        message: 'The host could not load the inbox.',
        detail: inboxErrorMessage(error),
        action: TextButton(
          onPressed: () => ref.invalidate(_threadsProvider(filters)),
          child: const Text('Retry'),
        ),
      ),
      AsyncValue(value: null) => const Center(
        child: CircularProgressIndicator(),
      ),
      _ => RefreshIndicator(
        onRefresh: () => ref.refresh(_threadsProvider(filters).future),
        child: ListView(
          padding: AleraTokens.pagePadding,
          children: <Widget>[
            _InboxFilters(
              inboxes: inboxes,
              filters: filters,
              onInbox: controller.setInbox,
              onStatus: controller.setStatus,
            ),
            const SizedBox(height: AleraTokens.spaceMd),
            if (visible.isEmpty)
              AleraEmptyState(
                icon: AleraIcons.inbox,
                message: filters.isFiltered
                    ? 'No questions match these filters.'
                    : 'No questions yet. Ask an agent to start a conversation.',
                action: filters.isFiltered
                    ? TextButton(
                        onPressed: controller.clear,
                        child: const Text('Clear Filters'),
                      )
                    : null,
              )
            else
              for (final thread in visible)
                InboxThreadRow(
                  thread: thread,
                  onOpen: () => unawaited(
                    Navigator.of(context).push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => InboxThreadScreen(
                          hostId: hostId,
                          threadId: thread.threadId,
                        ),
                      ),
                    ),
                  ),
                ),
            if (threads.value?.nextBefore != null)
              LoadMoreButton(
                onLoad: ref.read(_threadsProvider(filters).notifier).loadMore,
              ),
          ],
        ),
      ),
    };
  }
}

/// Inbox addresses the host knows, from the summary and the loaded threads.
List<String> inboxAddresses(
  List<InboxSummaryEntry>? summary,
  List<InboxThread> threads,
) => <String>{
  for (final entry in summary ?? const <InboxSummaryEntry>[]) entry.inbox,
  for (final thread in threads) thread.inbox,
}.toList()..sort();

/// Purge Inbox, kept in the Activity app bar while Questions is open.
class const InboxPurgeMenu({super.key, required final String hostId})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final summary = ref.watch(mobileInboxSummaryProvider(hostId)).value;
    final filters = ref.watch(mobileInboxListControllerProvider(hostId));
    final threads = ref
        .watch(
          mobileInboxThreadsProvider(
            hostId,
            inbox: filters.inbox,
            status: filters.status,
          ),
        )
        .value;
    final inboxes = inboxAddresses(
      summary,
      threads?.items ?? const <InboxThread>[],
    );
    return PopupMenuButton<String>(
      tooltip: 'More Actions',
      onSelected: (inbox) => unawaited(_purge(context, ref, inbox)),
      itemBuilder: (context) => <PopupMenuEntry<String>>[
        for (final inbox in inboxes)
          PopupMenuItem<String>(
            value: inbox,
            height: AleraTokens.minTapTarget,
            child: Text('Purge $inbox'),
          ),
      ],
    );
  }

  Future<void> _purge(BuildContext context, WidgetRef ref, String inbox) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: 'Purge Inbox',
        message:
            'Delete every question and reply of $inbox on this host. This cannot be undone.',
        confirmLabel: 'Purge',
        destructive: true,
      ),
    );
    if (confirmed != true || !context.mounted) return;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final repository = await ref.read(
        mobileInboxRepositoryProvider(hostId).future,
      );
      await repository.purge(inbox);
      ref.read(mobileInboxListControllerProvider(hostId).notifier).clear();
      messenger.showSnackBar(SnackBar(content: Text('Purged $inbox')));
    } on Object catch (error, stackTrace) {
      showActionFailure(
        messenger,
        action: 'purge $inbox',
        error: error,
        stackTrace: stackTrace,
        message: actionFailureMessage('purge $inbox', inboxErrorMessage(error)),
      );
    }
  }
}

class const _InboxFilters({
  required final List<String> inboxes,
  required final MobileInboxListState filters,
  required final ValueChanged<String?> onInbox,
  required final ValueChanged<InboxQuestionStatus?> onStatus,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Wrap(
      spacing: AleraTokens.space8,
      runSpacing: AleraTokens.space8,
      children: <Widget>[
        if (inboxes.length > 1)
          for (final inbox in inboxes)
            AleraChip(
              label: inbox,
              leading: filters.inbox == inbox ? AleraIcons.check : null,
              onTap: () => onInbox(filters.inbox == inbox ? null : inbox),
            ),
        for (final status in InboxQuestionStatus.filterable)
          AleraChip(
            label: status.label,
            leading: filters.status == status ? AleraIcons.check : null,
            onTap: () => onStatus(filters.status == status ? null : status),
          ),
      ],
    );
  }
}

/// One conversation: subject, recipient, status and unread replies.
class const InboxThreadRow({
  super.key,
  required final InboxThread thread,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final unread = thread.unreadReplyCount;
    return Card(
      child: InkWell(
        onTap: onOpen,
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            crossAxisAlignment: .start,
            children: <Widget>[
              Row(
                children: <Widget>[
                  Expanded(
                    child: Text(
                      thread.subject,
                      maxLines: 2,
                      overflow: .ellipsis,
                      style: theme.textTheme.titleSmall?.copyWith(
                        fontWeight: unread > 0 ? .w700 : null,
                      ),
                    ),
                  ),
                  if (unread > 0) ...<Widget>[
                    const SizedBox(width: AleraTokens.space8),
                    AleraBadge(
                      label: unread == 1
                          ? '1 New Reply'
                          : '$unread New Replies',
                      tone: AleraBadgeTone.accent,
                    ),
                  ],
                ],
              ),
              const SizedBox(height: AleraTokens.space4),
              Text(
                thread.recipientLabel,
                maxLines: 1,
                overflow: .ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              const SizedBox(height: AleraTokens.space8),
              Row(
                children: <Widget>[
                  AleraBadge(
                    label: thread.status.label,
                    tone: inboxStatusTone(thread.status),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: Text(
                      '${thread.inbox} · ${inboxAgeLabel(thread.lastActivityAt, DateTime.now().toUtc())}',
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
