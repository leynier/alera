import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_animation_clock.dart';
import 'package:alera/src/design_system/feedback/alera_paced_animation.dart';
import 'package:alera/src/design_system/feedback/alera_paced_progress_indicator.dart';
import 'package:alera/src/design_system/feedback/alera_shimmer_text.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/pull_requests/presentation/pull_request_check_icon.dart';
import 'package:alera/src/features/workbench/presentation/widgets/agent_run_spinner.dart';
import 'package:alera/src/features/workbench/presentation/widgets/agent_run_state_indicator.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _agent = AgentRunSharedSpinner(
  size: 11,
  color: AleraTokens.warning,
  strokeWidth: 1.7,
);
const _check = PullRequestCheckIcon(status: .inProgress, conclusion: .pending);
const _shimmer = AleraShimmerScope(child: AleraShimmerText(text: 'Working'));
const _progress = SizedBox.square(
  dimension: 16,
  child: AleraPacedProgressIndicator(strokeWidth: 2),
);

const _maximumFramesPerSecond = 20;

AleraAnimationClock get _clock => AleraAnimationClock.instance;

Widget _app(Widget child) => MaterialApp(
  home: Scaffold(
    body: Align(alignment: Alignment.topLeft, child: child),
  ),
);

/// How many frames the app asks for in one second when the display could show
/// one every 5 ms, and draws them.
Future<int> _framesInOneSecond(WidgetTester tester) async {
  await tester.pump();
  var frames = 0;
  for (var elapsed = 0; elapsed < 1000; elapsed += 5) {
    await tester.binding.delayed(const Duration(milliseconds: 5));
    if (tester.binding.hasScheduledFrame) {
      frames += 1;
      await tester.pump();
    }
  }
  return frames;
}

double _turns(WidgetTester tester) => tester
    .widget<RotationTransition>(
      find.descendant(
        of: find.byType(PullRequestCheckIcon),
        matching: find.byType(RotationTransition),
      ),
    )
    .turns
    .value;

void main() {
  tearDown(() {
    // Every widget is gone by now, so nothing may be left on the clock.
    expect(_clock.clientCount, 0);
    expect(_clock.isRunning, isFalse);
  });

  for (final (name, widget) in <(String, Widget)>[
    ('a working agent', _agent),
    ('a running check', _check),
    ('a shimmer', _shimmer),
    ('a progress indicator', _progress),
  ]) {
    testWidgets('$name draws at most 20 frames per second', (tester) async {
      await tester.pumpWidget(_app(widget));

      expect(
        await _framesInOneSecond(tester),
        inInclusiveRange(_maximumFramesPerSecond - 1, _maximumFramesPerSecond),
      );
      // A running ticker would ask for a frame at every refresh.
      expect(tester.binding.transientCallbackCount, 0);
    });
  }

  testWidgets('all kinds together draw no more frames than one', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(
        const Column(
          children: <Widget>[
            _agent,
            _agent,
            _check,
            _shimmer,
            _shimmer,
            _progress,
          ],
        ),
      ),
    );

    expect(_clock.clientCount, 6);
    expect(
      await _framesInOneSecond(tester),
      lessThanOrEqualTo(_maximumFramesPerSecond),
    );
  });

  testWidgets('one that starts later joins the same steps', (tester) async {
    final more = ValueNotifier<bool>(false);
    addTearDown(more.dispose);
    await tester.pumpWidget(
      _app(
        ValueListenableBuilder<bool>(
          valueListenable: more,
          builder: (context, value, _) =>
              Column(children: <Widget>[_agent, if (value) _check]),
        ),
      ),
    );
    await tester.binding.delayed(const Duration(milliseconds: 23));
    more.value = true;

    expect(
      await _framesInOneSecond(tester),
      lessThanOrEqualTo(_maximumFramesPerSecond),
    );
  });

  testWidgets('keeps the speed of one turn per period', (tester) async {
    await tester.pumpWidget(_app(_check));
    final start = _turns(tester);

    await tester.pump(AleraTokens.durationSpin ~/ 4);
    expect(_turns(tester), closeTo(start + 0.25, 0.001));
    await tester.pump(AleraTokens.durationSpin ~/ 4 * 3);
    expect(_turns(tester), closeTo(start, 0.001));
  });

  testWidgets('stands still while the window is hidden and goes on from the '
      'same picture', (tester) async {
    await tester.pumpWidget(_app(_check));
    await tester.pump(const Duration(milliseconds: 300));
    final before = _turns(tester);
    expect(before, greaterThan(0));

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    expect(_clock.isRunning, isTrue);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    expect(_clock.isRunning, isFalse);
    await tester.binding.delayed(const Duration(milliseconds: 1730));
    expect(_turns(tester), before);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    expect(_clock.isRunning, isTrue);
    await tester.pump();
    expect(_turns(tester), before);
    await tester.pump(AleraAnimationClock.interval);
    expect(
      _turns(tester),
      closeTo(
        before +
            AleraAnimationClock.interval.inMilliseconds /
                AleraTokens.durationSpin.inMilliseconds,
        0.001,
      ),
    );
  });

  group('draws nothing', () {
    Future<void> expectStopsAndGoesOn(
      WidgetTester tester,
      Widget Function(bool visible) build,
    ) async {
      final visible = ValueNotifier<bool>(true);
      addTearDown(visible.dispose);
      await tester.pumpWidget(
        _app(
          ValueListenableBuilder<bool>(
            valueListenable: visible,
            builder: (context, value, _) => build(value),
          ),
        ),
      );
      expect(await _framesInOneSecond(tester), greaterThan(0));

      visible.value = false;
      // The frame that hides it, and the one step that finds it gone.
      await tester.pump();
      await tester.pump(AleraAnimationClock.interval);
      expect(await _framesInOneSecond(tester), 0);
      expect(_clock.isRunning, isFalse);

      visible.value = true;
      await tester.pump();
      expect(_clock.isRunning, isTrue);
      expect(await _framesInOneSecond(tester), greaterThan(0));
    }

    testWidgets('when its place is closed', (tester) async {
      await expectStopsAndGoesOn(
        tester,
        (visible) => visible ? _agent : const SizedBox.shrink(),
      );
    });

    testWidgets('behind an overlay that keeps its state', (tester) async {
      await expectStopsAndGoesOn(
        tester,
        (visible) =>
            Visibility(visible: visible, maintainState: true, child: _agent),
      );
    });

    testWidgets('in an offstage tab', (tester) async {
      await expectStopsAndGoesOn(
        tester,
        (visible) => Offstage(offstage: !visible, child: _agent),
      );
    });

    testWidgets('in a transparent subtree', (tester) async {
      await expectStopsAndGoesOn(
        tester,
        (visible) => Opacity(opacity: visible ? 1 : 0, child: _agent),
      );
    });

    testWidgets('when it is clipped away', (tester) async {
      await expectStopsAndGoesOn(
        tester,
        (visible) => SizedBox(
          width: 100,
          height: 20,
          child: ClipRect(
            child: OverflowBox(
              alignment: Alignment.topLeft,
              maxHeight: 100,
              child: Padding(
                padding: EdgeInsets.only(top: visible ? 0 : 60),
                child: _agent,
              ),
            ),
          ),
        ),
      );
    });
  });

  testWidgets('draws nothing under a page that covers it', (tester) async {
    await tester.pumpWidget(_app(_agent));
    final navigator = tester.state<NavigatorState>(find.byType(Navigator));
    navigator.push(
      MaterialPageRoute<void>(builder: (_) => const Scaffold(body: Text('up'))),
    );
    await tester.pumpAndSettle();
    expect(await _framesInOneSecond(tester), 0);

    navigator.pop();
    await tester.pumpAndSettle();
    expect(await _framesInOneSecond(tester), greaterThan(0));
  });

  testWidgets('draws nothing while scrolled away, in a row of its own or '
      'inside a tall one', (tester) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      _app(
        SizedBox(
          height: 200,
          child: ListView(
            controller: scroll,
            children: const <Widget>[
              // Taller than the viewport, with the check in its lower part.
              Column(
                children: <Widget>[
                  SizedBox(height: 240),
                  _check,
                  SizedBox(height: 44),
                ],
              ),
              // Mounted from the start, because the list keeps 250 px ready.
              SizedBox(height: 100, child: _agent),
            ],
          ),
        ),
      ),
    );
    expect(_clock.clientCount, 2);
    expect(await _framesInOneSecond(tester), 0);

    scroll.jumpTo(60);
    await tester.pump();
    expect(_clock.isRunning, isTrue);
    final before = _turns(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(_turns(tester), isNot(before));

    scroll.jumpTo(0);
    await tester.pump();
    await tester.pump(AleraAnimationClock.interval);
    await tester.pump();
    expect(_clock.isRunning, isFalse);
    expect(await _framesInOneSecond(tester), 0);
  });

  testWidgets('a place that cannot be computed counts as on the screen', (
    tester,
  ) async {
    Future<bool> onScreen(Matrix4 transform) async {
      await tester.pumpWidget(
        _app(Transform(transform: transform, child: _agent)),
      );
      return AleraAnimationClock.isOnScreen(
        tester.renderObject(find.byType(AgentRunSharedSpinner)),
      );
    }

    expect(await onScreen(Matrix4.identity()), isTrue);
    expect(
      await onScreen(Matrix4.translationValues(double.infinity, 0, 0)),
      isTrue,
    );
    expect(await onScreen(Matrix4.translationValues(5000, 0, 0)), isFalse);
    // The step that finds it gone.
    await tester.pump(AleraAnimationClock.interval);
    expect(_clock.isRunning, isFalse);
    expect(AleraAnimationClock.isOnScreen(null), isFalse);
  });

  testWidgets('reduced motion shows a still picture that still means running', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final still = ValueNotifier<bool>(true);
    addTearDown(still.dispose);
    await tester.pumpWidget(
      _app(
        ValueListenableBuilder<bool>(
          valueListenable: still,
          builder: (context, value, _) => MediaQuery(
            data: MediaQuery.of(context).copyWith(disableAnimations: value),
            child: Column(
              children: <Widget>[
                AgentRunStateIndicator(
                  status: AgentStatusEntry(
                    terminalSessionId: 'tab-1',
                    workspaceId: 'workspace-1',
                    tabId: 'tab-1',
                    agentType: .codex,
                    state: .working,
                    prompt: '',
                    updatedAt: .utc(2026),
                    stateStartedAt: .utc(2026),
                  ),
                ),
                _check,
                _shimmer,
                _progress,
              ],
            ),
          ),
        ),
      ),
    );

    expect(await _framesInOneSecond(tester), 0);
    expect(_clock.clientCount, 0);
    expect(find.byType(AgentRunSharedSpinner), findsOneWidget);
    expect(find.byType(Icon), findsOneWidget);
    expect(find.text('Working'), findsOneWidget);
    // The indicator rests on its longest arc, not on the dot it starts with.
    expect(
      tester
          .widget<CircularProgressIndicator>(
            find.byType(CircularProgressIndicator),
          )
          .controller!
          .value,
      greaterThan(0),
    );
    // One from the glyph of the agent and one from the shimmer text.
    expect(find.bySemanticsLabel('Working'), findsNWidgets(2));

    still.value = false;
    expect(await _framesInOneSecond(tester), greaterThan(0));
    expect(find.bySemanticsLabel('Working'), findsNWidgets(2));
    semantics.dispose();
  });

  testWidgets('a step repaints and does not build', (tester) async {
    var builds = 0;
    await tester.pumpWidget(
      _app(
        AleraPacedAnimation(
          period: const Duration(seconds: 1),
          builder: (context, progress, moving) {
            builds += 1;
            return CustomPaint(
              size: const Size.square(11),
              painter: AgentRunSpinnerPainter(
                progress: progress,
                color: AleraTokens.warning,
                strokeWidth: 1.7,
              ),
            );
          },
        ),
      ),
    );
    expect(await _framesInOneSecond(tester), greaterThan(0));
    expect(builds, 1);
  });
}
