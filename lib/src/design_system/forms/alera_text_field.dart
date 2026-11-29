import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_clipboard_paste_action.dart';
import 'package:alera/src/design_system/forms/alera_command_enter_shortcuts.dart';
import 'package:alera/src/design_system/forms/alera_text_actions_scope.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

/// Styled text input.
///
/// - Default ([dense] == false): relies on the global `inputDecorationTheme`
///   (the standard surface-variant field used in dialogs and settings).
/// - [dense] == true: the compact filled variant. Defaults to a surface fill
///   for surface-variant backgrounds (sidebars). On a surface chrome bar,
///   pass [fillColor] as [AleraTokens.surfaceVariant] so the field still
///   contrasts.
class const AleraTextField({
  super.key,
  final TextEditingController? controller,
  final FocusNode? focusNode,
  final String? labelText,
  final String? hintText,
  final String? errorText,
  final IconData? prefixIcon,
  final Widget? suffix,
  final TextInputType? keyboardType,
  final List<TextInputFormatter>? inputFormatters,
  final TextAlignVertical? textAlignVertical,
  final ValueChanged<String>? onChanged,
  final ValueChanged<String>? onSubmitted,
  final VoidCallback? onEditingComplete,
  final VoidCallback? onTap,
  this.onPaste,
  this.onCommandEnter,
  final bool autofocus = false,
  final bool dense = false,
  final double denseHeight = defaultDenseHeight,
  this.fillColor,
  final bool readOnly = false,
  final bool? enabled,
  final bool obscureText = false,
  final bool enableSuggestions = true,
  final bool autocorrect = true,
  this.textActionsEnabled = true,
  final int? minLines,
  final int? maxLines = 1,
}) extends StatelessWidget {
  /// Handles a paste before the default text action runs.
  ///
  /// Return `true` when the callback consumed the clipboard. Returning
  /// `false` preserves Flutter's normal text-paste behavior.
  final Future<bool> Function()? onPaste;

  /// Submits the surrounding form on Control+Enter or Cmd+Enter.
  ///
  /// Plain Enter still inserts a newline in multiline fields.
  final VoidCallback? onCommandEnter;

  /// Dense fill color. Defaults to [AleraTokens.surface].
  final Color? fillColor;

  /// Keeps this field's native editing menu without the Text Actions entry.
  final bool textActionsEnabled;

  /// Default height of the dense variant: `space32 + space8`.
  static const double defaultDenseHeight =
      AleraTokens.space32 + AleraTokens.space8;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final textActionsAvailable =
        textActionsEnabled &&
        AleraTextActionsScope.maybeOf(context)?.enabled == true;
    final contextMenuBuilder = onPaste != null || textActionsAvailable
        ? _buildContextMenu
        : null;
    if (!dense) {
      final field = TextField(
        controller: controller,
        focusNode: focusNode,
        autofocus: autofocus,
        keyboardType: keyboardType,
        inputFormatters: inputFormatters,
        textAlignVertical: textAlignVertical,
        onChanged: onChanged,
        onSubmitted: onSubmitted,
        onEditingComplete: onEditingComplete,
        onTap: onTap,
        contextMenuBuilder: contextMenuBuilder,
        readOnly: readOnly,
        enabled: enabled,
        obscureText: obscureText,
        enableSuggestions: enableSuggestions,
        autocorrect: autocorrect,
        minLines: minLines,
        maxLines: maxLines,
        decoration: InputDecoration(
          labelText: labelText,
          hintText: hintText,
          errorText: errorText,
          prefixIcon: prefixIcon == null ? null : Icon(prefixIcon, size: 16),
          suffixIcon: suffix,
        ),
      );
      return _withFieldWrappers(field);
    }

    final field = SizedBox(
      height: denseHeight,
      child: TextField(
        controller: controller,
        focusNode: focusNode,
        autofocus: autofocus,
        keyboardType: keyboardType,
        inputFormatters: inputFormatters,
        onChanged: onChanged,
        onSubmitted: onSubmitted,
        onEditingComplete: onEditingComplete,
        onTap: onTap,
        contextMenuBuilder: contextMenuBuilder,
        readOnly: readOnly,
        enabled: enabled,
        obscureText: obscureText,
        enableSuggestions: enableSuggestions,
        autocorrect: autocorrect,
        minLines: minLines,
        maxLines: maxLines,
        textAlignVertical: textAlignVertical ?? TextAlignVertical.center,
        style: theme.textTheme.bodySmall?.copyWith(
          color: AleraTokens.foreground,
        ),
        cursorColor: AleraTokens.foreground,
        decoration: InputDecoration(
          isDense: true,
          filled: true,
          fillColor: fillColor ?? AleraTokens.surface,
          labelText: labelText,
          hintText: hintText,
          errorText: errorText,
          hintStyle: theme.textTheme.bodySmall?.copyWith(
            color: AleraTokens.foregroundFaint,
          ),
          prefixIcon: prefixIcon == null
              ? null
              : Padding(
                  padding: const EdgeInsets.only(
                    left: AleraTokens.space8,
                    right: 4,
                  ),
                  child: Icon(
                    prefixIcon,
                    size: 14,
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
          prefixIconConstraints: BoxConstraints(
            minWidth: AleraTokens.space24,
            minHeight: denseHeight,
          ),
          suffixIcon: suffix,
          suffixIconConstraints: BoxConstraints(
            minWidth: AleraTokens.space24,
            minHeight: denseHeight,
          ),
          contentPadding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.space8,
            vertical: AleraTokens.space16,
          ),
          border: _denseBorder(AleraTokens.borderSubtle),
          enabledBorder: _denseBorder(AleraTokens.borderSubtle),
          focusedBorder: _denseBorder(AleraTokens.border),
        ),
      ),
    );
    return _withFieldWrappers(field);
  }

  Widget _withFieldWrappers(Widget field) {
    return AleraCommandEnterShortcuts(
      onCommandEnter: onCommandEnter,
      child: _withPasteAction(field),
    );
  }

  Widget _withPasteAction(Widget field) {
    final paste = onPaste;
    if (paste == null) {
      return field;
    }
    return Actions(
      actions: <Type, Action<Intent>>{
        PasteTextIntent: AleraClipboardPasteAction(paste),
      },
      child: field,
    );
  }

  Widget _buildContextMenu(
    BuildContext context,
    EditableTextState editableTextState,
  ) {
    return AleraTextActionsScope.buildContextMenu(
      context,
      editableTextState,
      onPaste: onPaste,
      textActionsEnabled: textActionsEnabled,
    );
  }

  OutlineInputBorder _denseBorder(Color color) => OutlineInputBorder(
    borderRadius: .circular(AleraTokens.radiusMd),
    borderSide: BorderSide(color: color),
  );
}
