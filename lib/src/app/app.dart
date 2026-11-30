import 'package:alera/src/app/app_navigation.dart';
import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/core/build_flavor.dart';
import 'package:alera/src/features/app_window/presentation/app_window_lifecycle_scope.dart';
import 'package:alera/src/features/ai_dictation/presentation/ai_dictation_download_bootstrap.dart';
import 'package:alera/src/features/diagnostics/presentation/diagnostics_settings_scope.dart';
import 'package:alera/src/features/error_reporting/presentation/error_notification_host.dart';
import 'package:alera/src/features/shell/presentation/alera_shell_page.dart';
import 'package:alera/src/features/text_actions/presentation/text_actions_scope.dart';
import 'package:alera/src/features/updater/presentation/update_availability_watch.dart';
import 'package:alera/src/features/desktop_presence/presentation/desktop_presence_scope.dart';
import 'package:alera/src/features/runtime_host/presentation/runtime_host_quit_gate_scope.dart';
import 'package:material_ui/material_ui.dart';
import 'package:alera/src/design_system/compat/legacy_material_scope.dart';

class const AleraApp({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: kAleraAppName,
      navigatorKey: aleraNavigatorKey,
      home: const RuntimeHostQuitGateScope(
        child: DesktopPresenceScope(child: AleraShellPage()),
      ),
      debugShowCheckedModeBanner: false,
      builder: (context, child) {
        // Covers dependencies that still import package:flutter/material.dart.
        return AleraLegacyMaterialBridge(
          child: AiDictationDownloadBootstrap(
            child: AppWindowLifecycleScope(
              child: DiagnosticsSettingsScope(
                child: UpdateAvailabilityWatch(
                  child: Stack(
                    children: <Widget>[
                      TextActionsScope(child: child ?? const SizedBox.shrink()),
                      const ErrorNotificationHost(),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
      },
      theme: aleraDarkTheme,
      darkTheme: aleraDarkTheme,
      themeMode: .dark,
    );
  }
}
