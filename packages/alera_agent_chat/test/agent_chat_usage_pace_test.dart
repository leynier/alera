import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:test/test.dart';

AgentChatUsageWindow _window(double used, {int? minutes = 300}) =>
    AgentChatUsageWindow.fromJson(<String, Object?>{
      'id': 'five_hour',
      'kind': 'session',
      'label': 'Session',
      'usedPercent': used,
      'resetsAt': '2026-11-28T15:00:00Z',
      'windowDurationMins': ?minutes,
    });

void main() {
  // Two of the five hours have gone by.
  final now = DateTime.utc(2026, 11, 28, 12);

  test('reads the window length and the time gone by', () {
    final window = _window(10);
    expect(window.windowMinutes, 300);
    expect(window.elapsedShare(now), closeTo(0.4, 1e-9));
  });

  test('pace compares usage with the time gone by', () {
    expect(_window(60).pace(now), AgentChatUsagePace.ahead);
    expect(_window(42).pace(now), AgentChatUsagePace.on);
    expect(_window(20).pace(now), AgentChatUsagePace.under);
  });

  test('a window without a length has no pace', () {
    expect(_window(60, minutes: null).pace(now), isNull);
  });
}
