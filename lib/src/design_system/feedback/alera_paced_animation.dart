import 'package:alera/src/design_system/feedback/alera_animation_clock.dart';
import 'package:flutter/widgets.dart';

/// Builds an endless animation off [progress], which runs from 0 to 1 once
/// per period. The builder does not run again on each step: repaint or rebuild
/// from [progress].
///
/// [moving] is false with reduced motion and under a disabled [TickerMode].
typedef AleraPacedAnimationBuilder = Widget Function(
  BuildContext context,
  AnimationController progress,
  bool moving,
);

/// An animation that repeats for as long as work goes on, such as a spinner.
///
/// It takes its steps from [AleraAnimationClock] instead of a ticker of its
/// own: about 20 per second, shared with every other one, and none while
/// nobody can see it. With reduced motion [progress] stays at [restingValue].
class const AleraPacedAnimation({
  super.key,
  required final Duration period,
  required final AleraPacedAnimationBuilder builder,
  final double restingValue = 0,
}) extends StatefulWidget {
  @override
  State<AleraPacedAnimation> createState() => _AleraPacedAnimationState();
}

class _AleraPacedAnimationState extends State<AleraPacedAnimation>
    with SingleTickerProviderStateMixin
    implements AleraAnimationClockClient {
  // Never started. A controller only because Flutter's progress indicators
  // accept no other animation.
  late final AnimationController _progress;
  bool _moving = false;

  @override
  void initState() {
    super.initState();
    _progress = AnimationController(vsync: this, duration: widget.period);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final still = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    final moving = !still && TickerMode.valuesOf(context).enabled;
    if (moving != _moving) {
      _moving = moving;
      if (moving) {
        AleraAnimationClock.instance.add(this);
      } else {
        AleraAnimationClock.instance.remove(this);
      }
    }
    if (still) {
      _progress.value = widget.restingValue;
    } else if (moving) {
      clockTick(AleraAnimationClock.instance.elapsed);
    }
  }

  @override
  void dispose() {
    AleraAnimationClock.instance.remove(this);
    _progress.dispose();
    super.dispose();
  }

  @override
  RenderObject? get clockRenderObject => context.findRenderObject();

  @override
  void clockTick(Duration elapsed) {
    final period = widget.period.inMicroseconds;
    _progress.value = (elapsed.inMicroseconds % period) / period;
  }

  @override
  Widget build(BuildContext context) =>
      RepaintBoundary(child: widget.builder(context, _progress, _moving));
}
