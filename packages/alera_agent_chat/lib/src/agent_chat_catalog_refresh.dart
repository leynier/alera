/// How often opening a model picker may ask the host to look for new models.
/// The host probes every agent for it, so the picker does not ask each time.
const Duration agentChatCatalogRefreshInterval = Duration(minutes: 5);

/// Lets a model picker ask the host for a fresh model list when it opens, at
/// most once per [interval] for each key (a host and workspace). The picker
/// keeps showing the list it has while the refresh runs.
class AgentChatCatalogRefreshThrottle {
  AgentChatCatalogRefreshThrottle({
    this.interval = agentChatCatalogRefreshInterval,
    DateTime Function()? clock,
  }) : _clock = clock ?? DateTime.now;

  final Duration interval;
  final DateTime Function() _clock;
  final Map<String, DateTime> _last = <String, DateTime>{};

  /// Whether a refresh for [key] may start now; true records it as started.
  bool claim(String key) {
    final now = _clock();
    final last = _last[key];
    if (last != null && now.difference(last) < interval) return false;
    _last[key] = now;
    return true;
  }

  /// Forgets a refresh that failed, so the next open may try again.
  void release(String key) => _last.remove(key);
}
