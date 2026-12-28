import 'dart:math' as math;

import 'package:alera/src/design_system/feedback/alera_paced_animation.dart';
import 'package:material_ui/material_ui.dart';

/// The spinner of a working agent.
///
/// An agent can work for hours, so it paints off the shared animation clock:
/// twenty working agents cost one repaint per step, with no build or layout
/// work in the list.
class const AgentRunSharedSpinner({
  super.key,
  required final double size,
  required final Color color,
  required final double strokeWidth,
}) extends StatelessWidget {
  static const Duration period = Duration(milliseconds: 1400);

  @override
  Widget build(BuildContext context) => AleraPacedAnimation(
    period: period,
    builder: (context, progress, _) => CustomPaint(
      size: .square(size),
      painter: AgentRunSpinnerPainter(
        progress: progress,
        color: color,
        strokeWidth: strokeWidth,
      ),
    ),
  );
}

/// Draws the indeterminate arc for one agent run off [progress].
class AgentRunSpinnerPainter({
  required final Animation<double> progress,
  required final Color color,
  required final double strokeWidth,
}) extends CustomPainter {
  this : super(repaint: progress);

  static const double _sweep = 4.7;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round
      ..strokeWidth = strokeWidth
      ..color = color;
    final inset = strokeWidth / 2;
    final rect = Rect.fromLTWH(
      inset,
      inset,
      size.width - strokeWidth,
      size.height - strokeWidth,
    );
    canvas.drawArc(rect, progress.value * 2 * math.pi, _sweep, false, paint);
  }

  @override
  bool shouldRepaint(AgentRunSpinnerPainter oldDelegate) {
    return oldDelegate.color != color ||
        oldDelegate.strokeWidth != strokeWidth ||
        !identical(oldDelegate.progress, progress);
  }
}
