import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

/// Something that moves for as long as work goes on, driven by
/// [AleraAnimationClock].
abstract interface class AleraAnimationClockClient {
  /// The render object whose place on the screen decides whether it moves.
  RenderObject? get clockRenderObject;

  /// Shows the state of the animation at [elapsed].
  void clockTick(Duration elapsed);
}

/// The one clock of every endless animation in the app.
///
/// On Linux each frame composites the whole window in software, however
/// little changed, so endless animations must not follow the display refresh.
/// They advance here together, 20 times per second, and any number of them
/// costs the frames of one.
///
/// The clock stands still, without a timer or a frame, while the window is
/// hidden and while no client is on the screen. Its time stands still too, so
/// an animation goes on from the picture it stopped at.
class AleraAnimationClock._() with WidgetsBindingObserver {
  static final AleraAnimationClock instance = AleraAnimationClock._();

  /// The cadence that sustained terminal output also has. One step turns a
  /// spinner by 13 to 15 degrees, about two pixels at the rim of a 16 px icon.
  static const Duration interval = Duration(milliseconds: 50);

  /// Whether each client is on the screen, as of the last look.
  final Map<AleraAnimationClockClient, bool> _clients =
      <AleraAnimationClockClient, bool>{};
  Duration _elapsed = Duration.zero;
  Timer? _timer;
  int _lastTick = 0;
  bool _windowVisible = true;
  bool _lookScheduled = false;
  bool _lookDue = false;

  Duration get elapsed => _elapsed;

  @visibleForTesting
  bool get isRunning => _timer != null;

  @visibleForTesting
  int get clientCount => _clients.length;

  void add(AleraAnimationClockClient client) {
    if (_clients.isEmpty) {
      final binding = WidgetsBinding.instance;
      binding.addObserver(this);
      _windowVisible = _isVisible(binding.lifecycleState);
    }
    _clients[client] = false;
    _lookDue = true;
    _scheduleLook();
  }

  void remove(AleraAnimationClockClient client) {
    if (_clients.remove(client) == null) {
      return;
    }
    if (_clients.isEmpty) {
      WidgetsBinding.instance.removeObserver(this);
      _elapsed = Duration.zero;
    }
    _syncTimer();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _windowVisible = _isVisible(state);
    _syncTimer();
  }

  static bool _isVisible(AppLifecycleState? state) => switch (state) {
    null || AppLifecycleState.resumed || AppLifecycleState.inactive => true,
    _ => false,
  };

  // Only a frame can bring a client on or off the screen, and after a frame
  // the layout is settled. A post-frame callback does not request one.
  void _scheduleLook() {
    if (_lookScheduled) {
      return;
    }
    _lookScheduled = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _lookScheduled = false;
      if (_clients.isEmpty) {
        return;
      }
      _scheduleLook();
      // While the clock runs, one look per tick is enough. While it stands
      // still every frame may be the one that brings a client back.
      if (_lookDue || _timer == null) {
        _lookDue = false;
        _look();
        _syncTimer();
      }
    }, debugLabel: 'AleraAnimationClock.look');
  }

  void _look() {
    for (final client in _clients.keys.toList(growable: false)) {
      _clients[client] = isOnScreen(client.clockRenderObject);
    }
  }

  void _syncTimer() {
    if (!_windowVisible || !_clients.containsValue(true)) {
      _timer?.cancel();
      _timer = null;
      return;
    }
    if (_timer != null) {
      return;
    }
    _lastTick = 0;
    _timer = Timer.periodic(interval, _advance);
  }

  // `Timer.tick` also counts intervals missed while the isolate was busy, so
  // the animations keep their wall-clock speed.
  void _advance(Timer timer) {
    final steps = timer.tick - _lastTick;
    _lastTick = timer.tick;
    _elapsed += interval * steps;
    _lookDue = true;
    for (final MapEntry(key: client, value: onScreen)
        in _clients.entries.toList(growable: false)) {
      if (onScreen) {
        client.clockTick(_elapsed);
      }
    }
  }

  /// Whether some part of [target] is painted inside the window: not in an
  /// offstage or fully transparent subtree, and not scrolled or clipped away.
  ///
  /// A place that cannot be computed counts as on the screen, because an
  /// animation too many costs less than one that looks stuck.
  @visibleForTesting
  static bool isOnScreen(RenderObject? target) {
    if (target is! RenderBox || !target.attached || !target.hasSize) {
      return false;
    }
    var rect = Offset.zero & target.size;
    RenderObject child = target;
    var parent = child.parent;
    while (parent != null && parent is! RenderView) {
      if (!parent.paintsChild(child)) {
        return false;
      }
      final transform = Matrix4.identity();
      parent.applyPaintTransform(child, transform);
      rect = MatrixUtils.transformRect(transform, rect);
      if (!rect.isFinite) {
        return true;
      }
      final clip = parent.describeApproximatePaintClip(child);
      if (clip != null) {
        if (!rect.overlaps(clip)) {
          return false;
        }
        rect = rect.intersect(clip);
      }
      child = parent;
      parent = child.parent;
    }
    return parent is! RenderView || rect.overlaps(Offset.zero & parent.size);
  }
}
