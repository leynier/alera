import 'package:alera/src/features/app_window/application/app_window_platform.dart';
import 'package:alera/src/features/desktop_presence/application/desktop_presence_providers.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Watches agent status and desktop settings so the tray icon and dock badge
/// stay in sync. Mounted once at the app root.
class const DesktopPresenceScope({super.key, required final Widget child})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (supportsDesktopAppWindowState) {
      ref.watch(desktopPresenceSyncProvider);
    }
    return child;
  }
}
