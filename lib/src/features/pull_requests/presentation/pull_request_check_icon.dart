import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_paced_animation.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/pull_requests/domain/review_check.dart';
import 'package:material_ui/material_ui.dart';

/// Presentational icon for a single check's status/conclusion. Pure: derives an
/// icon and token color from [status] and [conclusion] with no Riverpod reads.
/// The running/pending loader rotates off the shared animation clock.
class const PullRequestCheckIcon({
  super.key,
  required final ReviewCheckStatus status,
  required final ReviewCheckConclusion conclusion,
  final double size = 16,
}) extends StatelessWidget {
  bool get _spinning =>
      status != ReviewCheckStatus.completed ||
      conclusion == ReviewCheckConclusion.pending;

  @override
  Widget build(BuildContext context) {
    final (icon, color) = _iconAndColor();
    final child = Icon(icon, size: size, color: color);
    if (!_spinning) {
      return child;
    }
    return AleraPacedAnimation(
      period: AleraTokens.durationSpin,
      builder: (context, progress, _) =>
          RotationTransition(turns: progress, child: child),
    );
  }

  (IconData, Color) _iconAndColor() {
    if (_spinning) {
      return (AleraIcons.loading, AleraTokens.warning);
    }
    return switch (conclusion) {
      ReviewCheckConclusion.success => (
        AleraIcons.success,
        AleraTokens.success,
      ),
      ReviewCheckConclusion.failure ||
      ReviewCheckConclusion.cancelled ||
      ReviewCheckConclusion.timedOut ||
      ReviewCheckConclusion.actionRequired => (
        AleraIcons.cancel,
        AleraTokens.error,
      ),
      ReviewCheckConclusion.neutral || ReviewCheckConclusion.skipped => (
        AleraIcons.circle,
        AleraTokens.foregroundMuted,
      ),
      ReviewCheckConclusion.pending => (
        AleraIcons.loading,
        AleraTokens.warning,
      ),
    };
  }
}
