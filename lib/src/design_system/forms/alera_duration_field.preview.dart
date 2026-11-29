import 'package:alera/src/design_system/alera_preview.dart';
import 'package:alera/src/design_system/forms/alera_duration_field.dart';
import 'package:material_ui/material_ui.dart';

@AleraPreview(name: 'Minutes', group: 'Duration field', size: Size(320, 100))
Widget aleraDurationFieldPreview() => AleraDurationField(
  labelText: 'Inactivity Timeout',
  seconds: 900,
  onChanged: (_) {},
);

@AleraPreview(name: 'Error', group: 'Duration field', size: Size(320, 120))
Widget aleraDurationFieldErrorPreview() => AleraDurationField(
  labelText: 'Precheck Timeout',
  seconds: 5,
  units: const <AleraDurationUnit>[
    AleraDurationUnit.seconds,
    AleraDurationUnit.minutes,
  ],
  errorText: 'Use at least 10 seconds.',
  onChanged: (_) {},
);
