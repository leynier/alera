import 'dart:io';
import 'dart:typed_data';

import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_attachment_previews.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_image_viewer.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Opens a message's sent images full screen at the one tapped, [index] in
/// [images]: those this phone picked from their files, uploaded ones from the
/// host's copy. Images neither can read are left out of the pager.
Future<void> openAgentChatAttachmentViewer(
  BuildContext context,
  List<AgentChatAttachment> images,
  int index,
) async {
  final scope = AgentChatScope.maybeOf(context);
  final container = ProviderScope.containerOf(context, listen: false);
  final viewer = <AgentChatViewerImage>[];
  var initial = 0;
  for (final (position, attachment) in images.indexed) {
    final image = await _viewerImage(container, scope, attachment);
    if (image == null) continue;
    if (position <= index) initial = viewer.length;
    viewer.add(image);
  }
  if (viewer.isEmpty || !context.mounted) return;
  await showAgentChatImageViewer(
    context,
    images: viewer,
    initialIndex: initial,
  );
}

Future<AgentChatViewerImage?> _viewerImage(
  ProviderContainer container,
  AgentChatScope? scope,
  AgentChatAttachment attachment,
) async {
  final name = attachment.displayName;
  final path = attachment.localSourcePath;
  if (path != null) {
    final file = File(path);
    if (await file.exists()) {
      return AgentChatViewerImage(
        image: FileImage(file),
        name: name,
        bytes: file.readAsBytes,
      );
    }
  }
  final attachmentId = attachment.attachmentId;
  if (scope == null ||
      attachmentId == null ||
      !agentChatAttachmentHostReadable(attachment)) {
    return null;
  }
  Uint8List? bytes;
  try {
    bytes =
        container
            .read(agentChatAttachmentCacheProvider)
            .peek(
              agentChatAttachmentCacheKey(
                scope.hostId,
                scope.workspaceId,
                scope.chatId,
                attachmentId,
              ),
            )
            ?.bytes ??
        (await container.read(
          agentChatAttachmentPreviewProvider(
            scope.hostId,
            scope.workspaceId,
            scope.chatId,
            attachmentId,
          ).future,
        ))?.bytes;
  } on Object {
    bytes = null;
  }
  final ready = bytes;
  if (ready == null) return null;
  return AgentChatViewerImage(
    image: MemoryImage(ready),
    name: name,
    bytes: () async => ready,
  );
}
