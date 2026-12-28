import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_paced_animation.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

const Duration _shimmerSweepPeriod = Duration(milliseconds: 1400);

/// Where every [AleraShimmerText] below may move.
class const AleraShimmerScope({super.key, required super.child})
    extends InheritedWidget {
  static bool _includes(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AleraShimmerScope>() != null;

  @override
  bool updateShouldNotify(AleraShimmerScope oldWidget) => false;
}

/// Muted [text] with a highlight sweeping across it, for transient states
/// such as Thinking, Working or Streaming.
///
/// The base color is [style]'s color, or `foregroundMuted` without one, and
/// the highlight is `foreground`, so a base as bright as `foreground` hides
/// the sweep: pass a muted or faint color. The sweep takes its steps from the
/// shared animation clock, repaints without building anything, and needs an
/// [AleraShimmerScope] ancestor; without one, with animations disabled, or
/// under a disabled [TickerMode] the text renders statically in the base
/// color.
class const AleraShimmerText({
  super.key,
  required final String text,
  final TextStyle? style,
  final int? maxLines,
  final TextOverflow? overflow,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final baseColor = style?.color ?? AleraTokens.foregroundMuted;
    final label = Text(
      text,
      style: (style ?? const TextStyle()).copyWith(color: baseColor),
      maxLines: maxLines,
      overflow: overflow,
    );
    if (!AleraShimmerScope._includes(context)) {
      return label;
    }
    return AleraPacedAnimation(
      period: _shimmerSweepPeriod,
      builder: (context, progress, moving) => moving
          ? _AleraShimmerMask(
              phase: progress,
              baseColor: baseColor,
              highlightColor: AleraTokens.foreground,
              child: label,
            )
          : label,
    );
  }
}

class const _AleraShimmerMask({
  required final ValueListenable<double> phase,
  required final Color baseColor,
  required final Color highlightColor,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  _RenderAleraShimmerMask createRenderObject(BuildContext context) {
    return _RenderAleraShimmerMask(
      phase: phase,
      baseColor: baseColor,
      highlightColor: highlightColor,
    );
  }

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderAleraShimmerMask renderObject,
  ) {
    renderObject
      ..phase = phase
      ..baseColor = baseColor
      ..highlightColor = highlightColor;
  }
}

/// Paints its child through a moving gradient mask, repainting (never
/// rebuilding or relaying out) whenever the shared phase advances.
class _RenderAleraShimmerMask({
  required this._phase,
  required this._baseColor,
  required this._highlightColor,
}) extends RenderProxyBox {
  ValueListenable<double> _phase;
  Color _baseColor;
  Color _highlightColor;

  set phase(ValueListenable<double> value) {
    if (identical(value, _phase)) {
      return;
    }
    if (attached) {
      _phase.removeListener(markNeedsPaint);
      value.addListener(markNeedsPaint);
    }
    _phase = value;
    markNeedsPaint();
  }

  set baseColor(Color value) {
    if (value == _baseColor) {
      return;
    }
    _baseColor = value;
    markNeedsPaint();
  }

  set highlightColor(Color value) {
    if (value == _highlightColor) {
      return;
    }
    _highlightColor = value;
    markNeedsPaint();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _phase.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _phase.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  ShaderMaskLayer? get layer => super.layer as ShaderMaskLayer?;

  @override
  bool get alwaysNeedsCompositing => child != null;

  @override
  void paint(PaintingContext context, Offset offset) {
    if (child == null) {
      layer = null;
      return;
    }
    // The band starts fully left of the text and leaves fully right of it,
    // so each sweep enters and exits smoothly.
    final width = size.width;
    final band = Rect.fromLTWH(
      width * (2 * _phase.value - 1),
      0,
      width,
      size.height,
    );
    final mask = layer ?? ShaderMaskLayer();
    mask
      ..shader = LinearGradient(
        colors: <Color>[_baseColor, _highlightColor, _baseColor],
      ).createShader(band)
      ..maskRect = offset & size
      ..blendMode = BlendMode.srcIn;
    layer = mask;
    context.pushLayer(mask, super.paint, offset);
  }
}
