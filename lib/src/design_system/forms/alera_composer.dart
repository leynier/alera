import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/forms/alera_clipboard_paste_action.dart';
import 'package:alera/src/design_system/forms/alera_ime_composition_key_guard.dart';
import 'package:alera/src/design_system/forms/alera_text_actions_scope.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:material_ui/material_ui.dart';

class const AleraComposer({
  super.key,
  required final TextEditingController controller,
  required final FocusNode focusNode,
  required final VoidCallback onSend,
  required final VoidCallback onClose,
  required final List<AleraTextActionMenuItem> textActions,
  required final ValueChanged<String> onTextActionSelected,
  this.onPaste,

  /// A strip above the attachments and the field, such as an
  /// `AleraComposerBanner` naming an edit in progress.
  final Widget? header,
  final Widget? attachmentBar,
  final Widget? footer,
  final Widget? trailingAction,
  final bool hasAttachments = false,
  final bool enabled = true,
  final String hintText = 'Write a prompt for this terminal',
}) extends StatefulWidget {
  /// Handles a paste before the default text action runs.
  ///
  /// Return `true` when the callback consumed the clipboard. Returning
  /// `false` preserves Flutter's normal text-paste behavior.
  final Future<bool> Function()? onPaste;

  @override
  State<AleraComposer> createState() => _AleraComposerState();
}

class _AleraComposerState extends State<AleraComposer> {
  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_handleControllerChanged);
  }

  @override
  void didUpdateWidget(AleraComposer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_handleControllerChanged);
      widget.controller.addListener(_handleControllerChanged);
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_handleControllerChanged);
    super.dispose();
  }

  void _handleControllerChanged() => setState(() {});

  bool get _canSend =>
      widget.enabled &&
      (widget.controller.text.trim().isNotEmpty || widget.hasAttachments);

  bool get _hasSelection {
    final value = widget.controller.value;
    final selection = value.selection;
    return selection.isValid &&
        !selection.isCollapsed &&
        selection.start >= 0 &&
        selection.end <= value.text.length;
  }

  void _send() {
    if (_canSend) {
      widget.onSend();
    }
  }

  void _insertLineBreak() {
    if (!widget.enabled) {
      return;
    }
    final value = widget.controller.value;
    final selection = value.selection;
    final start = selection.start < 0 ? value.text.length : selection.start;
    final end = selection.end < 0 ? value.text.length : selection.end;
    widget.controller.value = value.copyWith(
      text: value.text.replaceRange(start, end, '\n'),
      selection: .collapsed(offset: start + 1),
      composing: .empty,
    );
  }

  Widget _buildTextField(BuildContext context) {
    final field = TextField(
      controller: widget.controller,
      focusNode: widget.focusNode,
      enabled: widget.enabled,
      minLines: 2,
      maxLines: 6,
      textInputAction: .newline,
      style: Theme.of(context).textTheme.bodyMedium,
      contextMenuBuilder: (context, editableTextState) {
        return AleraTextActionsScope.buildContextMenu(
          context,
          editableTextState,
          onPaste: widget.onPaste,
        );
      },
      decoration: InputDecoration(
        hintText: widget.hintText,
        filled: true,
        fillColor: Colors.transparent,
        hoverColor: Colors.transparent,
        contentPadding: const EdgeInsets.fromLTRB(
          AleraTokens.space12,
          AleraTokens.space16,
          AleraTokens.space12,
          AleraTokens.space8,
        ),
        border: .none,
        enabledBorder: .none,
        focusedBorder: .none,
        disabledBorder: .none,
      ),
    );
    final onPaste = widget.onPaste;
    if (onPaste == null) {
      return field;
    }
    return Actions(
      actions: <Type, Action<Intent>>{
        PasteTextIntent: AleraClipboardPasteAction(onPaste),
      },
      child: field,
    );
  }

  @override
  Widget build(BuildContext context) {
    final textActionsEnabled = widget.textActions.isNotEmpty && _hasSelection;
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: AleraTokens.surfaceVariant,
          borderRadius: BorderRadius.circular(AleraTokens.radiusXl),
          border: Border.all(color: AleraTokens.border),
        ),
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            ?widget.header,
            ?widget.attachmentBar,
            CallbackShortcuts(
              bindings: <ShortcutActivator, VoidCallback>{
                const SingleActivator(.enter, includeRepeats: false): _send,
                const SingleActivator(.enter, shift: true): _insertLineBreak,
                const SingleActivator(
                  .enter,
                  control: true,
                  includeRepeats: false,
                ): _send,
                const SingleActivator(
                  .enter,
                  meta: true,
                  includeRepeats: false,
                ): _send,
                const SingleActivator(.escape): widget.onClose,
              },
              child: AleraImeCompositionKeyGuard(
                controller: widget.controller,
                child: _buildTextField(context),
              ),
            ),
            if (widget.footer case final Widget footer)
              footer
            else
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  AleraTokens.space8,
                  0,
                  AleraTokens.space8,
                  AleraTokens.space8,
                ),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: Row(
                          mainAxisSize: .min,
                          children: <Widget>[
                            _TextActionsMenu(
                              actions: widget.textActions,
                              enabled: textActionsEnabled,
                              onSelected: widget.onTextActionSelected,
                            ),
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(width: AleraTokens.space8),
                    ?widget.trailingAction,
                    if (widget.trailingAction != null)
                      const SizedBox(width: AleraTokens.space4),
                    AleraIconButton(
                      key: const ValueKey<String>('composer-send-button'),
                      tooltip: 'Send Prompt',
                      icon: AleraIcons.arrowUp,
                      iconColor: _canSend
                          ? AleraTokens.onAccent
                          : AleraTokens.foregroundFaint,
                      backgroundColor: _canSend
                          ? AleraTokens.accent
                          : AleraTokens.surface,
                      borderRadius: AleraTokens.radiusPill,
                      minSize: AleraTokens.space32,
                      onPressed: _canSend ? _send : null,
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class const _TextActionsMenu({
  required final List<AleraTextActionMenuItem> actions,
  required final bool enabled,
  required final ValueChanged<String> onSelected,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final tooltip = actions.isEmpty
        ? 'No Text Actions Available'
        : enabled
        ? 'Text Actions'
        : 'Select Prompt Text to Use Text Actions';
    return Tooltip(
      message: tooltip,
      child: PopupMenuButton<String>(
        enabled: enabled,
        tooltip: '',
        onSelected: onSelected,
        constraints: const BoxConstraints(minWidth: 220),
        color: AleraTokens.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          side: const BorderSide(color: AleraTokens.border),
        ),
        itemBuilder: (context) => <PopupMenuEntry<String>>[
          PopupMenuItem<String>(
            enabled: false,
            height: AleraTokens.space32,
            padding: const .symmetric(horizontal: AleraTokens.space8),
            child: Text(
              'Select Text Action',
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.foregroundFaint),
            ),
          ),
          for (final action in actions)
            AleraDropdownEntry<String>(value: action.id, label: action.label),
        ],
        child: MouseRegion(
          cursor: enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space4,
            ),
            child: Row(
              mainAxisSize: .min,
              children: <Widget>[
                Icon(
                  AleraIcons.ai,
                  size: AleraTokens.space16,
                  color: enabled
                      ? AleraTokens.foregroundMuted
                      : AleraTokens.foregroundFaint,
                ),
                const SizedBox(width: AleraTokens.space6),
                Text(
                  'Text Actions',
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: enabled
                        ? AleraTokens.foregroundMuted
                        : AleraTokens.foregroundFaint,
                  ),
                ),
                const SizedBox(width: AleraTokens.space4),
                const Icon(
                  AleraIcons.chevronDown,
                  size: AleraTokens.space16,
                  color: AleraTokens.foregroundFaint,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
