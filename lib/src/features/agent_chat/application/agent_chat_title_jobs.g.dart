// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_chat_title_jobs.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The chats of a workspace whose title job is running, so their tab and
/// sidebar titles glimmer whether or not the chat is open. Fed by the
/// runtime's chat changes; a regeneration started here through [expect]
/// also reports how it ended in a toast.

@ProviderFor(AgentChatTitleJobs)
final agentChatTitleJobsProvider = AgentChatTitleJobsFamily._();

/// The chats of a workspace whose title job is running, so their tab and
/// sidebar titles glimmer whether or not the chat is open. Fed by the
/// runtime's chat changes; a regeneration started here through [expect]
/// also reports how it ended in a toast.
final class AgentChatTitleJobsProvider
    extends $NotifierProvider<AgentChatTitleJobs, Set<String>> {
  /// The chats of a workspace whose title job is running, so their tab and
  /// sidebar titles glimmer whether or not the chat is open. Fed by the
  /// runtime's chat changes; a regeneration started here through [expect]
  /// also reports how it ended in a toast.
  AgentChatTitleJobsProvider._({
    required AgentChatTitleJobsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'agentChatTitleJobsProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentChatTitleJobsHash();

  @override
  String toString() {
    return r'agentChatTitleJobsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  AgentChatTitleJobs create() => AgentChatTitleJobs();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Set<String> value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Set<String>>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is AgentChatTitleJobsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentChatTitleJobsHash() =>
    r'5ba73a186bb635f009295d6d81db27d7d9dcf901';

/// The chats of a workspace whose title job is running, so their tab and
/// sidebar titles glimmer whether or not the chat is open. Fed by the
/// runtime's chat changes; a regeneration started here through [expect]
/// also reports how it ended in a toast.

final class AgentChatTitleJobsFamily extends $Family
    with
        $ClassFamilyOverride<
          AgentChatTitleJobs,
          Set<String>,
          Set<String>,
          Set<String>,
          String
        > {
  AgentChatTitleJobsFamily._()
    : super(
        retry: null,
        name: r'agentChatTitleJobsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  /// The chats of a workspace whose title job is running, so their tab and
  /// sidebar titles glimmer whether or not the chat is open. Fed by the
  /// runtime's chat changes; a regeneration started here through [expect]
  /// also reports how it ended in a toast.

  AgentChatTitleJobsProvider call(String workspaceId) =>
      AgentChatTitleJobsProvider._(argument: workspaceId, from: this);

  @override
  String toString() => r'agentChatTitleJobsProvider';
}

/// The chats of a workspace whose title job is running, so their tab and
/// sidebar titles glimmer whether or not the chat is open. Fed by the
/// runtime's chat changes; a regeneration started here through [expect]
/// also reports how it ended in a toast.

abstract class _$AgentChatTitleJobs extends $Notifier<Set<String>> {
  late final _$args = ref.$arg as String;
  String get workspaceId => _$args;

  Set<String> build(String workspaceId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<Set<String>, Set<String>>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<Set<String>, Set<String>>,
              Set<String>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
