import 'dart:io';
import 'dart:typed_data';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_image_annotation_file.dart';
import 'package:material_ui/material_ui.dart';

/// Stores a drawn copy of the previewed image as [fileName] and returns
/// the path that now holds the attachment, or null when it was not stored.
typedef TerminalComposerImageDrawingSave = Future<String?> Function(
  Uint8List png,
  String fileName,
);

/// Shows the attachment at [path]. With [onSaveDrawing], the preview offers
/// Draw on Image, and a saved drawing replaces the image shown.
void showTerminalComposerImagePreview(
  BuildContext context,
  String path, {
  String? name,
  TerminalComposerImageDrawingSave? onSaveDrawing,
}) {
  showDialog<void>(
    context: context,
    barrierColor: AleraTokens.barrierDark,
    builder: (context) => TerminalComposerImagePreview(
      path: path,
      name: name,
      onSaveDrawing: onSaveDrawing,
    ),
  );
}

class const TerminalComposerImagePreview({
  super.key,
  required final String path,
  final String? name,
  final TerminalComposerImageDrawingSave? onSaveDrawing,
}) extends StatefulWidget {
  @override
  State<TerminalComposerImagePreview> createState() =>
      _TerminalComposerImagePreviewState();
}

class _TerminalComposerImagePreviewState
    extends State<TerminalComposerImagePreview> {
  // A saved drawing shows here without reopening the preview.
  late String _path = widget.path;
  bool _drawing = false;

  void _close() => Navigator.of(context).pop();

  @override
  Widget build(BuildContext context) {
    final onSaveDrawing = widget.onSaveDrawing;
    return Stack(
      key: const ValueKey<String>('terminal-composer-image-preview'),
      children: <Widget>[
        GestureDetector(
          key: const ValueKey<String>(
            'terminal-composer-image-preview-background',
          ),
          // A stray click outside the image must not lose a drawing.
          onTap: _drawing ? null : _close,
          child: const SizedBox.expand(),
        ),
        if (_drawing && onSaveDrawing != null)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space24),
            child: AgentChatImageAnnotationFileEditor(
              path: _path,
              name: widget.name ?? _path,
              onSave: (png, fileName) async {
                final saved = await onSaveDrawing(png, fileName);
                if (saved == null) return false;
                if (mounted) {
                  setState(() {
                    _path = saved;
                    _drawing = false;
                  });
                }
                return true;
              },
              onCancel: () => setState(() => _drawing = false),
            ),
          )
        else ...<Widget>[
          Center(
            child: InteractiveViewer(
              maxScale: 5,
              child: ClipRRect(
                borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                child: Image.file(
                  File(_path),
                  fit: .contain,
                  errorBuilder: (_, _, _) => const Icon(
                    AleraIcons.imageError,
                    size: AleraTokens.space48,
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
              ),
            ),
          ),
          Positioned(
            bottom: AleraTokens.space12,
            left: 0,
            right: 0,
            child: Row(
              mainAxisAlignment: .center,
              spacing: AleraTokens.space8,
              children: <Widget>[
                if (onSaveDrawing != null)
                  AleraIconButton(
                    key: const ValueKey<String>(
                      'terminal-composer-image-preview-draw',
                    ),
                    tooltip: 'Draw on Image',
                    icon: AleraIcons.drawOnImage,
                    iconColor: AleraTokens.foreground,
                    backgroundColor: AleraTokens.surface,
                    minSize: AleraTokens.space32,
                    onPressed: () => setState(() => _drawing = true),
                  ),
                AleraIconButton(
                  key: const ValueKey<String>(
                    'terminal-composer-image-preview-close',
                  ),
                  tooltip: 'Close Image Preview',
                  icon: AleraIcons.close,
                  iconColor: AleraTokens.foreground,
                  backgroundColor: AleraTokens.surface,
                  minSize: AleraTokens.space32,
                  onPressed: _close,
                ),
              ],
            ),
          ),
        ],
      ],
    );
  }
}
