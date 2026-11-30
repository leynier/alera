import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/hosts/presentation/host_list_screen.dart';
import 'package:alera_mobile/src/features/push_notifications/application/pending_push_intent_controller.dart';
import 'package:alera_mobile/src/features/push_notifications/application/push_coordinator.dart';
import 'package:alera_mobile/src/features/push_notifications/presentation/push_intent_router.dart';
import 'package:alera_mobile/src/features/updater/presentation/mobile_update_prompt.dart';
import 'package:alera_mobile/src/features/workbench/presentation/background_setup_job_host.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera_mobile/src/design_system/compat/legacy_material_scope.dart';

class const AleraMobileApp({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.watch(pushCoordinatorProvider);
    ref.listen(pendingPushIntentControllerProvider, (previous, next) {
      if (next == null) {
        return;
      }
      ref.read(pendingPushIntentControllerProvider.notifier).clear();
      WidgetsBinding.instance.addPostFrameCallback((_) {
        routePushIntent(ref, next);
      });
    });
    return MaterialApp(
      navigatorKey: aleraNavigatorKey,
      title: 'Alera',
      debugShowCheckedModeBanner: false,
      theme: buildAleraMobileDarkTheme(),
      // Wrapping the first route rather than `builder`, which mounts above the
      // Navigator and leaves the prompt without one to push a dialog onto.
      // Job cards sit in `builder` so they survive route changes, and hide
      // themselves while a create/retry form is open.
      builder: (context, child) {
        // Covers dependencies that still import package:flutter/material.dart.
        return AleraLegacyMaterialBridge(
          child: Stack(
            children: <Widget>[
              child ?? const SizedBox.shrink(),
              const BackgroundSetupJobHost(),
            ],
          ),
        );
      },
      home: const MobileUpdatePrompt(child: HostListScreen()),
    );
  }
}
