import 'package:alera_mobile/src/design_system/alera_preview.dart';
import 'package:alera_mobile/src/design_system/badges/alera_badge.preview.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.preview.dart';
import 'package:alera_mobile/src/design_system/forms/alera_date_time_field.preview.dart';
import 'package:alera_mobile/src/design_system/forms/alera_duration_field.preview.dart';
import 'package:alera_mobile/src/design_system/forms/alera_time_of_day_field.preview.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.preview.dart';
import 'package:alera_mobile/src/design_system/layout/alera_collapsible_section.preview.dart';
import 'package:alera_mobile/src/design_system/layout/alera_key_value_row.preview.dart';
import 'package:alera_mobile/src/design_system/menus/alera_action_sheet.preview.dart';
import 'package:alera_mobile/src/design_system/surfaces/alera_active_rail.preview.dart';
import 'package:alera_mobile/src/features/runs/presentation/run_gate_card.preview.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (name, buildPreview) in [
    ('Rename Host', aleraRenameDialogPreview),
    ('New Terminal', aleraActionSheetPreview),
    ('No paired hosts', aleraEmptyStatePreview),
    ('Could not load hosts', aleraEmptyStateErrorPreview),
    ('Needs Input', aleraBadgeTonesPreview),
    ('Checks Passing', aleraBadgeLeadingPreview),
    ('feat/active-rail', aleraActiveRailPreview),
    ('Approve Gate', runGateCardStagePreview),
    ('Kill And Failover', runGateCardStallPreview),
    ('Refresh', runGateCardStalePreview),
    ('Options', aleraCollapsibleSectionPreview),
    ('Description', aleraCollapsibleSectionCollapsedPreview),
    ('Schedule', aleraKeyValueRowPreview),
    ('Inactivity Timeout', aleraDurationFieldPreview),
    ('Use at least 10 seconds.', aleraDurationFieldErrorPreview),
    ('Time', aleraTimeOfDayFieldPreview),
    ('Starts', aleraDateTimeFieldPreview),
    ('Choose Date', aleraDateTimeFieldEmptyPreview),
  ]) {
    testWidgets('$name preview lays out within its phone viewport', (
      tester,
    ) async {
      const preview = AleraPreview();
      await tester.binding.setSurfaceSize(const Size(1200, 1200));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(
        MaterialApp(
          home: UnconstrainedBox(
            child: SizedBox.fromSize(
              size: preview.size,
              child: Builder(
                builder: (context) => preview.theme!().apply(
                  context,
                  preview.wrapper!(buildPreview()),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      expect(find.text(name), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('preview applies the dark Alera theme and Inter typography', (
    tester,
  ) async {
    const preview = AleraPreview();
    late ThemeData theme;
    await tester.pumpWidget(
      Directionality(
        textDirection: .ltr,
        child: Builder(
          builder: (context) => preview.theme!().apply(
            context,
            Builder(
              builder: (context) {
                theme = Theme.of(context);
                return const SizedBox.shrink();
              },
            ),
          ),
        ),
      ),
    );

    expect(preview.brightness, Brightness.dark);
    expect(theme.brightness, Brightness.dark);
    expect(theme.textTheme.bodyMedium?.fontFamily, 'Inter');
  });
}
