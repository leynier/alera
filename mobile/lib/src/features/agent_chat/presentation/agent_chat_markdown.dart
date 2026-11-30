import 'dart:async';
import 'dart:typed_data';

import 'package:alera_agent_chat/alera_agent_chat.dart';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/markdown/alera_markdown_view.dart';
import 'package:alera_mobile/src/features/agent_chat/application/agent_chat_view_memory.dart';
import 'package:alera_mobile/src/features/agent_chat/domain/agent_chat_link_target.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_image_viewer.dart';
import 'package:alera_mobile/src/features/chat_tasks/presentation/chat_task_open.dart';
import 'package:alera_mobile/src/features/updater/infra/mobile_external_browser.dart';
import 'package:alera_mobile/src/features/workbench/domain/workspace_markdown_uri_policy.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:http/http.dart' as http;

/// The chat a timeline row belongs to. Provided once by the chat body so
/// every message can open the files the agent names, so notices can say
/// which chat they are about, and so folds remember what the person opened.
class const AgentChatScope({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String chatId,
  required final String? cwd,
  final AgentChatViewMemory? memory,

  /// The chat's skills, so messages draw the ones they invoked as chips.
  final List<AgentChatProviderSkill> skills = const <AgentChatProviderSkill>[],

  /// Puts selected reply text into the draft as a quote; null where the
  /// chat has no composer.
  final ValueChanged<String>? onQuote,
  required super.child,
}) extends InheritedWidget {
  static AgentChatScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AgentChatScope>();

  @override
  bool updateShouldNotify(AgentChatScope oldWidget) =>
      hostId != oldWidget.hostId ||
      workspaceId != oldWidget.workspaceId ||
      chatId != oldWidget.chatId ||
      cwd != oldWidget.cwd ||
      !identical(memory, oldWidget.memory) ||
      !identical(skills, oldWidget.skills) ||
      (onQuote == null) != (oldWidget.onQuote == null);
}

/// Whether the fold under [key] is open: the person's own choice for this
/// chat when they made one, else [fallback].
bool agentChatFoldExpanded(
  BuildContext context,
  String key, {
  required bool fallback,
}) =>
    context.getInheritedWidgetOfExactType<AgentChatScope>()?.memory?.expansion(
      key,
    ) ??
    fallback;

/// Keeps a fold the person toggled the way they left it, across tab
/// switches and reconnects.
void agentChatRememberFold(
  BuildContext context,
  String key, {
  required bool expanded,
}) => context
    .getInheritedWidgetOfExactType<AgentChatScope>()
    ?.memory
    ?.rememberExpansion(key, expanded: expanded);

/// Agent Markdown in the shared viewer style. Web links open in the browser;
/// file links open the workspace file viewer, which the user asked for by
/// tapping, so it is the one navigation a message may cause.
///
/// A [quotable] message (an agent's reply) offers Quote on selected text,
/// which puts the selection into the draft as a blockquote.
class const AgentChatMarkdown({
  super.key,
  required final String text,
  final bool quotable = false,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) => AleraMarkdownView(
    data: text,
    imageBuilder: (context, url, width, height) => _tappableImage(
      context,
      url,
      width,
      height,
      agentChatMarkdownImageUrls(text),
    ),
    onLinkTap: (url) => unawaited(openAgentChatLink(context, url, ref: ref)),
    onQuote: quotable ? AgentChatScope.maybeOf(context)?.onQuote : null,
  );
}

Future<void> openAgentChatLink(
  BuildContext context,
  String url, {
  WidgetRef? ref,
}) async {
  final scope = AgentChatScope.maybeOf(context);
  final target = agentChatLinkTarget(url, cwd: scope?.cwd);
  switch (target) {
    case AgentChatChatLink(:final chat) when scope != null && ref != null:
      await openMobileChatTaskChat(
        context,
        ref,
        hostId: scope.hostId,
        chatId: chat.chatId,
        workspaceId: chat.workspaceId,
      );
    case AgentChatChatLink():
      return;
    case AgentChatExternalLink(:final uri):
      await openMobileExternalBrowser(uri);
    case AgentChatWorkspaceLink(:final path, :final line):
      if (scope == null || !context.mounted) return;
      await Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceFileViewerScreen(
            hostId: scope.hostId,
            workspaceId: scope.workspaceId,
            relativePath: path,
            highlightLine: line,
          ),
        ),
      );
    case null:
      if (context.mounted) {
        ScaffoldMessenger.maybeOf(context)?.showSnackBar(
          const SnackBar(content: Text('This link cannot be opened here.')),
        );
      }
  }
}

/// The remote images a message shows, in order, for the full-screen pager.
List<String> agentChatMarkdownImageUrls(String text) => <String>[
  for (final match in _markdownImage.allMatches(text))
    if (isSupportedMarkdownViewerRemoteImageUri(Uri.tryParse(match[1]!)))
      match[1]!,
];

final RegExp _markdownImage = RegExp(r'!\[[^\]]*\]\(<?([^)\s>]+)>?');

/// A Markdown image that opens the message's images full screen.
Widget _tappableImage(
  BuildContext context,
  String imageUrl,
  double? width,
  double? height,
  List<String> urls,
) {
  final image = _image(context, imageUrl, width, height);
  final index = urls.indexOf(imageUrl);
  if (index < 0) return image;
  return GestureDetector(
    onTap: () => unawaited(
      showAgentChatImageViewer(
        context,
        initialIndex: index,
        images: <AgentChatViewerImage>[
          for (final url in urls)
            AgentChatViewerImage(
              image: NetworkImage(url),
              name: Uri.tryParse(url)?.pathSegments.lastOrNull ?? 'Image',
              bytes: () => _download(url),
            ),
        ],
      ),
    ),
    child: image,
  );
}

Future<Uint8List?> _download(String url) async {
  final response = await http.get(Uri.parse(url));
  return response.statusCode == 200 ? response.bodyBytes : null;
}

Widget _image(
  BuildContext context,
  String imageUrl,
  double? width,
  double? height,
) {
  if (!isSupportedMarkdownViewerRemoteImageUri(Uri.tryParse(imageUrl))) {
    return _ImagePlaceholder(width: width, height: height);
  }
  return ClipRRect(
    borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
    child: Image.network(
      imageUrl,
      width: width,
      height: height,
      fit: .contain,
      errorBuilder: (_, _, _) =>
          _ImagePlaceholder(width: width, height: height),
    ),
  );
}

class const _ImagePlaceholder({final double? width, final double? height})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: width ?? AleraTokens.space48,
    height: height ?? AleraTokens.space48,
    alignment: Alignment.center,
    decoration: BoxDecoration(
      color: AleraTokens.surface,
      border: Border.all(color: AleraTokens.borderSubtle),
      borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
    ),
    child: const Icon(
      AleraIcons.imageError,
      color: AleraTokens.foregroundMuted,
    ),
  );
}
