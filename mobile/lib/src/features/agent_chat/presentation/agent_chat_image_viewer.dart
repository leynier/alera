import 'dart:async';
import 'dart:typed_data';

import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:gal/gal.dart';
import 'package:share_plus/share_plus.dart';

/// One image a chat shows: what draws it, its name, and its bytes for Save
/// and Share, read only when the person asks for them.
class const AgentChatViewerImage({
  required final ImageProvider image,
  required final String name,
  required final Future<Uint8List?> Function() bytes,
});

/// Saves image bytes to the phone's photo library.
typedef AgentChatImageSaver = Future<void> Function(
  Uint8List bytes,
  String name,
);

/// Shares image bytes through the system share sheet.
typedef AgentChatImageSharer = Future<void> Function(
  Uint8List bytes,
  String name,
  Rect? origin,
);

/// Opens [images] full screen at [initialIndex]: swipe between them, pinch
/// to zoom, and Save or Share from the bar or a long press.
Future<void> showAgentChatImageViewer(
  BuildContext context, {
  required List<AgentChatViewerImage> images,
  int initialIndex = 0,
  AgentChatImageSaver? save,
  AgentChatImageSharer? share,
}) {
  if (images.isEmpty) return Future<void>.value();
  return Navigator.of(context).push(
    MaterialPageRoute<void>(
      fullscreenDialog: true,
      builder: (context) => AgentChatImageViewer(
        images: images,
        initialIndex: initialIndex.clamp(0, images.length - 1),
        save: save ?? _saveToGallery,
        share: share ?? _shareImage,
      ),
    ),
  );
}

class const AgentChatImageViewer({
  super.key,
  required final List<AgentChatViewerImage> images,
  required final int initialIndex,
  required final AgentChatImageSaver save,
  required final AgentChatImageSharer share,
}) extends StatefulWidget {
  @override
  State<AgentChatImageViewer> createState() => _AgentChatImageViewerState();
}

class _AgentChatImageViewerState extends State<AgentChatImageViewer> {
  late final PageController _pages = PageController(
    initialPage: widget.initialIndex,
  );
  late int _index = widget.initialIndex;
  bool _busy = false;

  @override
  void dispose() {
    _pages.dispose();
    super.dispose();
  }

  AgentChatViewerImage get _current => widget.images[_index];

  Future<void> _act(
    Future<void> Function(Uint8List bytes, String name) action,
    String failure, {
    String? done,
  }) async {
    if (_busy) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    setState(() => _busy = true);
    try {
      final bytes = await _current.bytes();
      if (bytes == null) throw StateError('No image bytes');
      await action(bytes, _current.name);
      if (done != null) {
        messenger?.showSnackBar(SnackBar(content: Text(done)));
      }
    } on Object {
      messenger?.showSnackBar(SnackBar(content: Text(failure)));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _save() => unawaited(
    _act(widget.save, 'The image could not be saved.', done: 'Image saved'),
  );

  void _share(BuildContext anchor) {
    final box = anchor.findRenderObject() as RenderBox?;
    final origin = box == null || !box.hasSize
        ? null
        : box.localToGlobal(Offset.zero) & box.size;
    unawaited(
      _act(
        (bytes, name) => widget.share(bytes, name, origin),
        'The image could not be shared.',
      ),
    );
  }

  Future<void> _showActions() => showModalBottomSheet<void>(
    context: context,
    showDragHandle: true,
    builder: (sheet) => SafeArea(
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          ListTile(
            leading: const Icon(AleraIcons.saveImage),
            title: const Text('Save Image'),
            onTap: () {
              Navigator.of(sheet).pop();
              _save();
            },
          ),
          ListTile(
            leading: const Icon(AleraIcons.share),
            title: const Text('Share Image'),
            onTap: () {
              Navigator.of(sheet).pop();
              _share(context);
            },
          ),
        ],
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final count = widget.images.length;
    return Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(
        backgroundColor: Colors.black,
        foregroundColor: Colors.white,
        title: Text(
          count == 1 ? _current.name : '${_index + 1} of $count',
          overflow: .ellipsis,
        ),
        actions: <Widget>[
          IconButton(
            key: const ValueKey<String>('agent-chat-image-save'),
            tooltip: 'Save Image',
            onPressed: _busy ? null : _save,
            icon: const Icon(AleraIcons.saveImage),
          ),
          Builder(
            builder: (anchor) => IconButton(
              key: const ValueKey<String>('agent-chat-image-share'),
              tooltip: 'Share Image',
              onPressed: _busy ? null : () => _share(anchor),
              icon: const Icon(AleraIcons.share),
            ),
          ),
        ],
      ),
      body: PageView.builder(
        controller: _pages,
        itemCount: count,
        onPageChanged: (index) => setState(() => _index = index),
        itemBuilder: (context, index) => GestureDetector(
          onLongPress: () => unawaited(_showActions()),
          child: InteractiveViewer(
            maxScale: 6,
            child: Center(
              child: Semantics(
                image: true,
                label: widget.images[index].name,
                child: Image(
                  image: widget.images[index].image,
                  fit: BoxFit.contain,
                  errorBuilder: (_, _, _) => const Icon(
                    AleraIcons.imageError,
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

Future<void> _saveToGallery(Uint8List bytes, String name) async {
  if (!await Gal.hasPermission()) {
    if (!await Gal.requestPermission()) throw StateError('No photo access');
  }
  await Gal.putImageBytes(bytes, name: agentChatImageBaseName(name));
}

Future<void> _shareImage(Uint8List bytes, String name, Rect? origin) =>
    SharePlus.instance.share(
      ShareParams(
        files: <XFile>[
          XFile.fromData(
            bytes,
            mimeType: agentChatImageMimeType(bytes),
            name: agentChatImageFileName(name, bytes),
          ),
        ],
        sharePositionOrigin: origin,
      ),
    );

/// [name] without folders or extension, safe as a gallery file name.
String agentChatImageBaseName(String name) {
  final file = name.split(RegExp(r'[\\/]')).last.trim();
  final dot = file.lastIndexOf('.');
  final base = (dot > 0 ? file.substring(0, dot) : file).replaceAll(
    RegExp(r'[^A-Za-z0-9 ._-]'),
    '_',
  );
  return base.trim().isEmpty ? 'alera-image' : base.trim();
}

/// A file name for sharing [bytes], with the extension their type names.
String agentChatImageFileName(String name, Uint8List bytes) {
  final extension = switch (agentChatImageMimeType(bytes)) {
    'image/png' => 'png',
    'image/jpeg' => 'jpg',
    'image/gif' => 'gif',
    'image/webp' => 'webp',
    _ => 'png',
  };
  return '${agentChatImageBaseName(name)}.$extension';
}
