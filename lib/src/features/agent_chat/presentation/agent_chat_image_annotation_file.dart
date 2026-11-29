import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_image_annotation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:path/path.dart' as p;

/// Writes a drawn image to its own temporary folder so it keeps
/// [fileName], and returns its path. The composer then sends it like a
/// pasted picture.
Future<String> writeAgentChatAnnotatedImage(
  Uint8List png,
  String fileName,
) async {
  final directory = await Directory.systemTemp.createTemp('alera-drawing-');
  final file = File(p.join(directory.path, fileName));
  await file.writeAsBytes(png, flush: true);
  return file.path;
}

/// Decodes the first frame of the picture at [path] for drawing.
Future<ui.Image> loadAgentChatAnnotationImage(String path) async {
  final codec = await ui.instantiateImageCodec(await File(path).readAsBytes());
  try {
    return (await codec.getNextFrame()).image;
  } finally {
    codec.dispose();
  }
}

/// Opens [AgentChatImageAnnotationEditor] on the picture at [path] once it
/// decodes, and frees the decoded pixels when it closes.
class const AgentChatImageAnnotationFileEditor({
  super.key,
  required final String path,
  required final String name,
  required final AgentChatAnnotationSave onSave,
  required final VoidCallback onCancel,
  final VoidCallback? onSaved,
  final Future<ui.Image> Function(String path) load =
      loadAgentChatAnnotationImage,
}) extends StatefulWidget {
  @override
  State<AgentChatImageAnnotationFileEditor> createState() =>
      _AgentChatImageAnnotationFileEditorState();
}

class _AgentChatImageAnnotationFileEditorState
    extends State<AgentChatImageAnnotationFileEditor> {
  ui.Image? _image;
  bool _failed = false;
  bool _disposed = false;

  @override
  void initState() {
    super.initState();
    widget
        .load(widget.path)
        .then(
          (image) {
            if (_disposed) {
              image.dispose();
              return;
            }
            setState(() => _image = image);
          },
          onError: (Object _) {
            if (!_disposed) setState(() => _failed = true);
          },
        );
  }

  @override
  void dispose() {
    _disposed = true;
    _image?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final image = _image;
    if (image != null) {
      return AgentChatImageAnnotationEditor(
        image: image,
        name: widget.name,
        onSave: widget.onSave,
        onCancel: widget.onCancel,
        onSaved: widget.onSaved,
      );
    }
    if (!_failed) {
      return const Center(child: CircularProgressIndicator());
    }
    return Center(
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          const Icon(
            AleraIcons.imageError,
            size: AleraTokens.space48,
            color: AleraTokens.foregroundFaint,
          ),
          const SizedBox(height: AleraTokens.space8),
          const Text('This image cannot be drawn on.'),
          const SizedBox(height: AleraTokens.space8),
          TextButton(onPressed: widget.onCancel, child: const Text('Back')),
        ],
      ),
    );
  }
}
