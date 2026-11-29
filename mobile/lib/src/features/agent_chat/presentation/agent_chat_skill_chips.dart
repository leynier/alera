import 'dart:async';

import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/chips/alera_inline_chip.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/agent_chat/domain/agent_chat_text_links.dart';
import 'package:alera_mobile/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// A sent message's text, with the skills it invoked drawn as chips, as T3
/// Code's timeline does, and its links colored and tappable: web links open
/// the browser, file and chat links open in the app. Plain text stays the
/// selectable text it always was.
class const AgentChatUserBubbleText({
  super.key,
  required final String text,
  required final bool collapsed,
}) extends StatefulWidget {
  @override
  State<AgentChatUserBubbleText> createState() =>
      _AgentChatUserBubbleTextState();
}

class _AgentChatUserBubbleTextState extends State<AgentChatUserBubbleText> {
  final List<TapGestureRecognizer> _recognizers = <TapGestureRecognizer>[];

  @override
  void dispose() {
    _disposeRecognizers();
    super.dispose();
  }

  void _disposeRecognizers() {
    for (final recognizer in _recognizers) {
      recognizer.dispose();
    }
    _recognizers.clear();
  }

  @override
  Widget build(BuildContext context) {
    final text = widget.text;
    final collapsed = widget.collapsed;
    final skills =
        AgentChatScope.maybeOf(context)?.skills ??
        const <AgentChatProviderSkill>[];
    final segments = <(AgentChatProviderSkill?, List<AgentChatTextRun>)>[
      for (final segment in agentChatSkillTextSegments(text, skills))
        (
          segment.skill,
          segment.skill == null
              ? agentChatTextLinks(segment.text)
              : const <AgentChatTextRun>[],
        ),
    ];
    final linked = segments.any(
      (segment) => segment.$2.any((run) => run.link != null),
    );
    if (!linked && segments.every((segment) => segment.$1 == null)) {
      _disposeRecognizers();
      return collapsed
          ? Text(
              text,
              maxLines: agentChatMessageCollapseLines,
              overflow: .ellipsis,
            )
          : SelectableText(text);
    }
    Widget rich(WidgetRef? ref) {
      _disposeRecognizers();
      final rich = Text.rich(
        TextSpan(
          children: <InlineSpan>[
            for (final (skill, runs) in segments)
              if (skill != null)
                AleraInlineChip.span(
                  label: skill.label,
                  icon: AleraIcons.skill,
                  tooltip: '\$${skill.name}',
                )
              else
                for (final run in runs) _span(context, run, ref),
          ],
        ),
        maxLines: collapsed ? agentChatMessageCollapseLines : null,
        overflow: collapsed ? .ellipsis : null,
      );
      return collapsed ? rich : SelectionArea(child: rich);
    }

    // Chat links open through the app's providers; skill chips need none.
    return linked
        ? Consumer(builder: (context, ref, _) => rich(ref))
        : rich(null);
  }

  InlineSpan _span(BuildContext context, AgentChatTextRun run, WidgetRef? ref) {
    final link = run.link;
    if (link == null) return TextSpan(text: run.text);
    final recognizer = TapGestureRecognizer()
      ..onTap = () => unawaited(openAgentChatLink(context, link, ref: ref));
    _recognizers.add(recognizer);
    return TextSpan(
      text: run.text,
      style: const TextStyle(
        color: AleraTokens.info,
        decoration: TextDecoration.underline,
        decorationColor: AleraTokens.info,
      ),
      recognizer: recognizer,
    );
  }
}
