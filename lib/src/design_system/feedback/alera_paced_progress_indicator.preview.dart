import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/alera_preview.dart';
import 'package:alera/src/design_system/feedback/alera_paced_progress_indicator.dart';
import 'package:material_ui/material_ui.dart';

@AleraPreview(
  name: 'Paced progress indicator',
  group: 'Feedback',
  size: Size(80, 80),
)
Widget aleraPacedProgressIndicatorPreview() => const SizedBox.square(
  dimension: AleraTokens.space16,
  child: AleraPacedProgressIndicator(strokeWidth: AleraTokens.strokeSm),
);
