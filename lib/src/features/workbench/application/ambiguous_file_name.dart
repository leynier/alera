import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:path/path.dart' as p;

/// Refuses [relativePath] when its folder shows two entries by that name.
///
/// A name that is not valid UTF-8 is shown with U+FFFD in it. `dart:io` opens
/// the text itself, which can then be another file.
Future<void> refuseAmbiguousFileName(
  String relativePath, {
  required Future<List<native.WorkspaceFileEntry>> Function(String folder)
  listFolder,
}) async {
  if (!relativePath.contains('\u{FFFD}')) return;
  final folder = p.dirname(relativePath);
  final name = p.basename(relativePath);
  final siblings = await listFolder(folder == '.' ? '' : folder);
  if (siblings.where((entry) => entry.name == name).length > 1) {
    throw native.WorkspaceFileError(
      kind: native.WorkspaceFileErrorKind.invalidPath,
      context: 'More than one item is shown as "$name"',
    );
  }
}
