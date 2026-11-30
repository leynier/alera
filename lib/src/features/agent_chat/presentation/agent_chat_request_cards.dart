import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_inline_notice.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_key_value_row.dart';
import 'package:alera/src/design_system/menus/alera_menu_item.dart';
import 'package:alera/src/design_system/surfaces/alera_popover.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_approval_text_view.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_decline_feedback_dialog.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_elicitation_form.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:material_ui/material_ui.dart';

/// An approval the agent is blocked on: what it wants to run, change or read,
/// and exactly the decisions the runtime offers, in the runtime's order,
/// since a provider may not honor any other. Two are buttons (the first
/// decision and Decline when offered); the rest wait in an overflow. When the
/// provider takes feedback, a decline can also say what to do instead.
class const AgentChatApprovalCard({
  super.key,
  required final AgentChatRequest request,
  required final bool responding,
  required final bool enabled,
  required final ValueChanged<AgentChatApprovalDecision> onDecision,
  final ValueChanged<String>? onDeclineWithFeedback,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final command = agentChatJsonString(request.command);
    final cwd = agentChatJsonString(request.cwd);
    final path = agentChatJsonString(request.path);
    final detail = agentChatJsonString(request.detail);
    final expiresAt = request.expiresAt;
    final override = request.fullAccessOverride;
    final onFeedback = onDeclineWithFeedback;
    final canAct = enabled && !responding;
    return _RequestCardFrame(
      title: agentChatRequestTitle(request),
      responding: responding,
      actions: <Widget>[
        ...agentChatDecisionButtons(
          request.offeredDecisions,
          enabled: canAct,
          onDecision: onDecision,
        ),
        if (onFeedback != null && agentChatOffersDeclineFeedback(request))
          TextButton(
            key: const ValueKey<String>('agent-chat-decline-feedback'),
            onPressed: canAct
                ? () async {
                    final feedback = await showAgentChatDeclineFeedbackDialog(
                      context,
                    );
                    if (feedback != null) onFeedback(feedback);
                  }
                : null,
            child: const Text('$agentChatDeclineWithFeedbackLabel…'),
          ),
      ],
      children: <Widget>[
        if (override != null)
          AleraInlineNotice(
            tone: .warning,
            message: agentChatFullAccessOverrideMessage(override),
          ),
        ?_CappedBody.of(<Widget>[
          if (command != null) _MonoBlock(text: command),
          if (cwd != null)
            AleraKeyValueRow(
              label: 'Directory',
              value: agentChatApprovalTextInline(cwd),
              monospace: true,
            ),
          if (path != null)
            AleraKeyValueRow(
              label: 'Path',
              value: agentChatApprovalTextInline(path),
              monospace: true,
            ),
          if (detail != null)
            AgentChatApprovalTextView(
              text: detail,
              style: theme.textTheme.bodyMedium,
            ),
        ]),
        if (expiresAt != null)
          Text(
            'Expires at ${_clockTime(context, expiresAt)}',
            style: theme.textTheme.bodySmall?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
      ],
    );
  }
}

/// Input an MCP server asked for through the agent: a flat form, a link to
/// open, or a plain confirmation. A form with fields Alera cannot render is
/// explained instead, and only Decline and Cancel are offered for it.
class const AgentChatElicitationCard({
  super.key,
  required final AgentChatRequest request,
  required final bool responding,
  required final bool enabled,
  required final void Function(
    AgentChatElicitationAction action,
    Map<String, Object?>? content,
  )
  onRespond,
  final ValueChanged<String>? onOpenUrl,

  /// The form's entries when the owner keeps them across rebuilds, as the
  /// request dock does while the person pages between requests. The card
  /// disposes only a form it created itself.
  final AgentChatElicitationForm? form,
}) extends StatefulWidget {
  @override
  State<AgentChatElicitationCard> createState() =>
      _AgentChatElicitationCardState();
}

class _AgentChatElicitationCardState extends State<AgentChatElicitationCard> {
  AgentChatElicitationForm? _ownedForm;

  AgentChatElicitationForm get _form =>
      widget.form ??
      (_ownedForm ??= AgentChatElicitationForm(widget.request.elicitation));

  @override
  void didUpdateWidget(covariant AgentChatElicitationCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.request.id == widget.request.id) return;
    _ownedForm?.dispose();
    _ownedForm = null;
  }

  @override
  void dispose() {
    _ownedForm?.dispose();
    super.dispose();
  }

  void _accept(_ElicitationShape shape) =>
      widget.onRespond(.accept, switch (shape) {
        .form => _form.content(),
        .confirmation => const <String, Object?>{},
        _ => null,
      });

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final elicitation = widget.request.elicitation;
    final shape = _shapeOf(elicitation);
    final canRespond = widget.enabled && !widget.responding;
    final message = elicitation?.message.trim() ?? '';
    final url = elicitation?.url;
    final open = widget.onOpenUrl;
    final canAccept = switch (shape) {
      .form => _form.isValid,
      .link || .confirmation => true,
      .unsupported => false,
    };
    return _RequestCardFrame(
      title: agentChatRequestTitle(widget.request),
      responding: widget.responding,
      actions: <Widget>[
        if (shape != .unsupported)
          FilledButton(
            onPressed: canRespond && canAccept ? () => _accept(shape) : null,
            child: const Text('Accept'),
          ),
        TextButton(
          onPressed: canRespond ? () => widget.onRespond(.decline, null) : null,
          child: const Text('Decline'),
        ),
        TextButton(
          onPressed: canRespond ? () => widget.onRespond(.cancel, null) : null,
          child: const Text('Cancel'),
        ),
      ],
      children: <Widget>[
        ?_CappedBody.of(<Widget>[
          if (message.isNotEmpty)
            SelectableText(message, style: theme.textTheme.bodyMedium),
          if (shape == .form)
            AgentChatElicitationFields(
              form: _form,
              enabled: canRespond,
              onChanged: () => setState(() {}),
            ),
          if (shape == .link && url != null) ...<Widget>[
            _MonoBlock(text: url),
            // Only web links: the server chooses this URL, and other schemes
            // can launch local apps.
            if (open != null && _isWebUrl(url))
              Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton.icon(
                  onPressed: () => open(url),
                  icon: const Icon(
                    AleraIcons.external,
                    size: AleraTokens.iconMd,
                  ),
                  label: const Text('Open Link'),
                ),
              ),
          ],
          if (shape == .unsupported)
            const AleraInlineNotice(
              tone: .warning,
              message:
                  'This form cannot be filled in here. Decline or cancel it '
                  'instead.',
            ),
        ]),
      ],
    );
  }
}

/// A request Alera cannot answer, such as a client tool call or a credential
/// refresh. Any decisions the runtime does list are still offered.
class const AgentChatUnsupportedRequestCard({
  super.key,
  required final AgentChatRequest request,
  required final bool responding,
  required final bool enabled,
  required final ValueChanged<AgentChatApprovalDecision> onDecision,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final detail = agentChatJsonString(request.detail);
    return _RequestCardFrame(
      title: agentChatRequestTitle(request),
      responding: responding,
      actions: agentChatDecisionButtons(
        request.decisions,
        enabled: enabled && !responding,
        onDecision: onDecision,
      ),
      children: <Widget>[
        ?_CappedBody.of(<Widget>[
          if (detail != null)
            AgentChatApprovalTextView(
              text: detail,
              style: theme.textTheme.bodyMedium,
            ),
        ]),
        Text(
          "Alera cannot answer this type of request. Answer it from the "
          "agent's own client, or stop the turn to continue.",
          style: theme.textTheme.bodySmall?.copyWith(
            color: AleraTokens.foregroundMuted,
          ),
        ),
      ],
    );
  }
}

enum _ElicitationShape { form, link, confirmation, unsupported }

_ElicitationShape _shapeOf(AgentChatElicitation? elicitation) {
  if (elicitation == null) return .unsupported;
  if (elicitation.url != null) return .link;
  if (agentChatWireToken(elicitation.mode) == 'url') return .unsupported;
  if (elicitation.hasSupportedForm) return .form;
  // A form without fields only asks the user to confirm.
  return elicitation.properties.isEmpty ? .confirmation : .unsupported;
}

bool _isWebUrl(String url) {
  final scheme = Uri.tryParse(url)?.scheme.toLowerCase();
  return scheme == 'https' || scheme == 'http';
}

/// The decisions as controls: the first decision and Decline (when offered)
/// as buttons, the rest in an overflow, each group in the runtime's order.
/// [inline] draws them as text buttons, for a timeline row.
List<Widget> agentChatDecisionButtons(
  List<AgentChatApprovalDecision> decisions, {
  required bool enabled,
  required ValueChanged<AgentChatApprovalDecision> onDecision,
  bool inline = false,
}) {
  if (decisions.isEmpty) return const <Widget>[];
  final primary = <AgentChatApprovalDecision>{
    decisions.first,
    if (decisions.contains(AgentChatApprovalDecision.decline))
      AgentChatApprovalDecision.decline
    else if (decisions.length > 1)
      decisions[1],
  };
  final overflow = <AgentChatApprovalDecision>[
    for (final decision in decisions)
      if (!primary.contains(decision)) decision,
  ];
  return <Widget>[
    for (final decision in decisions)
      if (primary.contains(decision))
        if (inline)
          TextButton(
            key: ValueKey<String>('agent-chat-decision-${decision.wire}'),
            style: decision == decisions.first
                ? null
                : TextButton.styleFrom(
                    foregroundColor: AleraTokens.foregroundMuted,
                  ),
            onPressed: enabled ? () => onDecision(decision) : null,
            child: Text(agentChatDecisionLabel(decision)),
          )
        else if (decision == decisions.first)
          FilledButton(
            key: ValueKey<String>('agent-chat-decision-${decision.wire}'),
            onPressed: enabled ? () => onDecision(decision) : null,
            child: Text(agentChatDecisionLabel(decision)),
          )
        else
          OutlinedButton(
            key: ValueKey<String>('agent-chat-decision-${decision.wire}'),
            onPressed: enabled ? () => onDecision(decision) : null,
            child: Text(agentChatDecisionLabel(decision)),
          ),
    if (overflow.isNotEmpty)
      _DecisionOverflow(
        decisions: overflow,
        enabled: enabled,
        onDecision: onDecision,
      ),
  ];
}

class const _DecisionOverflow({
  required final List<AgentChatApprovalDecision> decisions,
  required final bool enabled,
  required final ValueChanged<AgentChatApprovalDecision> onDecision,
}) extends StatefulWidget {
  @override
  State<_DecisionOverflow> createState() => _DecisionOverflowState();
}

class _DecisionOverflowState extends State<_DecisionOverflow> {
  final AleraPopoverController _popover = AleraPopoverController();

  @override
  void dispose() {
    _popover.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AleraPopover(
      controller: _popover,
      toggleOnAnchorTap: false,
      width: AleraTokens.contextMenuWidth,
      builder: (context, close) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          for (final decision in widget.decisions)
            AleraMenuItem(
              key: ValueKey<String>('agent-chat-decision-${decision.wire}'),
              label: agentChatDecisionLabel(decision),
              selected: false,
              enabled: widget.enabled,
              onTap: () {
                close();
                widget.onDecision(decision);
              },
            ),
        ],
      ),
      child: AleraIconButton(
        key: const ValueKey<String>('agent-chat-decision-more'),
        tooltip: 'More Decisions',
        icon: AleraIcons.more,
        minSize: AleraTokens.iconButtonSm,
        onPressed: widget.enabled ? _popover.toggle : null,
      ),
    );
  }
}

String _clockTime(BuildContext context, DateTime value) =>
    MaterialLocalizations.of(context).formatTimeOfDay(
      TimeOfDay.fromDateTime(value.toLocal()),
      alwaysUse24HourFormat: true,
    );

class const _RequestCardFrame({
  required final String title,
  required final bool responding,
  required final List<Widget> children,
  required final List<Widget> actions,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    // A Material surface rather than a decorated box, so the ink of the
    // checkboxes and fields inside paints above the card color.
    return Material(
      color: AleraTokens.surfaceElevated,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        side: const BorderSide(color: AleraTokens.borderSubtle),
      ),
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space12),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space8,
          children: <Widget>[
            Row(
              children: <Widget>[
                Expanded(
                  child: Text(
                    title,
                    style: theme.textTheme.titleSmall?.copyWith(
                      fontWeight: .w600,
                    ),
                  ),
                ),
                if (responding) ...<Widget>[
                  const SizedBox(width: AleraTokens.space8),
                  const SizedBox.square(
                    dimension: AleraTokens.iconMd,
                    child: CircularProgressIndicator(
                      strokeWidth: AleraTokens.strokeSm,
                    ),
                  ),
                ],
              ],
            ),
            ...children,
            if (actions.isNotEmpty)
              Wrap(
                spacing: AleraTokens.space8,
                runSpacing: AleraTokens.space8,
                children: actions,
              ),
          ],
        ),
      ),
    );
  }
}

/// Request details in a scroll area capped at
/// [AleraTokens.agentChatRequestMaxHeight].
class const _CappedBody({required final List<Widget> children})
    extends StatelessWidget {
  /// Null when there is nothing to show, so the card leaves no gap for it.
  static Widget? of(List<Widget> children) =>
      children.isEmpty ? null : _CappedBody(children: children);

  @override
  Widget build(BuildContext context) {
    return ConstrainedBox(
      constraints: const BoxConstraints(
        maxHeight: AleraTokens.agentChatRequestMaxHeight,
      ),
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space8,
          children: children,
        ),
      ),
    );
  }
}

class const _MonoBlock({required final String text}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(AleraTokens.space8),
      decoration: BoxDecoration(
        color: AleraTokens.bg,
        borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
        border: Border.all(color: AleraTokens.borderSubtle),
      ),
      child: AgentChatApprovalTextView(
        text: text,
        style: AleraTokens.monoStyle.copyWith(color: AleraTokens.foreground),
      ),
    );
  }
}
