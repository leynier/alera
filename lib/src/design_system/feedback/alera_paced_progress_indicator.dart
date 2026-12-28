import 'package:alera/src/design_system/feedback/alera_paced_animation.dart';
import 'package:material_ui/material_ui.dart';

/// The circular progress indicator for work that can take minutes.
///
/// It looks like [CircularProgressIndicator] but takes its steps from the
/// shared animation clock, so it does not draw the window at every refresh.
class const AleraPacedProgressIndicator({
  super.key,
  final double? strokeWidth,
  final Color? color,
}) extends StatelessWidget {
  // The arc is at its longest here. At 0 it is a dot that reads as nothing.
  static const double _restingValue = 0.5 * 1333 / (1333 * 2222);

  @override
  Widget build(BuildContext context) => AleraPacedAnimation(
    period: CircularProgressIndicator.defaultAnimationDuration,
    restingValue: _restingValue,
    // The indicator starts a ticker of its own even when it is given a
    // controller, and that ticker would request every frame.
    builder: (context, progress, _) => TickerMode(
      enabled: false,
      child: CircularProgressIndicator(
        controller: progress,
        strokeWidth: strokeWidth,
        color: color,
      ),
    ),
  );
}
