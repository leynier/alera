import 'package:alera_mobile/src/design_system/alera_preview.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:material_ui/material_ui.dart';

@AleraPreview(name: 'Rename Host', group: 'Rename Dialog')
Widget aleraRenameDialogPreview() => const AleraRenameDialog(
  title: 'Rename Host',
  labelText: 'Host Name',
  initialValue: 'Alera Workstation',
  helperText: 'Leave empty to use the advertised host name',
  allowEmpty: true,
);
