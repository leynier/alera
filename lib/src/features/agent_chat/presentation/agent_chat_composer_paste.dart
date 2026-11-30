import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/workbench/domain/terminal_composer_attachment.dart';
import 'package:alera/src/features/workbench/infra/terminal_clipboard.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_controller.dart';

/// Takes files and pictures off [clipboard] into [composer]'s attachments;
/// true when nothing is left for the field to paste. A clipboard holding
/// text and a picture keeps both: the picture becomes an attachment and the
/// field pastes the text.
Future<bool> pasteIntoAgentChatComposer(
  TerminalComposerController composer,
  TerminalClipboard clipboard,
) async {
  try {
    final paths = await clipboard.readFilePaths();
    if (paths.isNotEmpty) {
      composer.addPathAttachments(paths, localSource: true);
      return true;
    }
  } on Object {
    // Text and image formats are still worth trying.
  }
  var hasText = false;
  try {
    final text = await clipboard.readText();
    hasText = text != null && text.isNotEmpty;
  } on Object {
    // Image-only clipboards can reject text reads on some platforms.
  }
  // A clipboard holding text and a picture pastes both: the picture joins
  // the attachments and the field pastes the text as usual.
  try {
    final imagePath = await clipboard.saveImageAsTempFile();
    if (imagePath == null || imagePath.isEmpty) return false;
    composer.addPathAttachment(
      imagePath,
      kind: TerminalComposerAttachmentKind.image,
      localSource: true,
    );
    return !hasText;
  } on Object {
    if (hasText) return false;
    AleraToast.publish(
      message: 'Could not paste clipboard image.',
      tone: .error,
    );
    return true;
  }
}
