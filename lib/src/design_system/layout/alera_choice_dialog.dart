import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:material_ui/material_ui.dart';

/// Compact modal with a title, supporting copy, a cancel action, a primary
/// action, and an optional secondary action.
///
/// Pops [primaryValue] / [secondaryValue] / `null` (cancel) from the
/// [Navigator]. Pass [destructiveSecondary] when the secondary action removes
/// or terminates work so it uses the error button style.
///
/// Pass [stackedActions] to stack primary, secondary, then cancel vertically
/// instead of the default secondary-on-top plus cancel/primary footer row.
class const AleraChoiceDialog<T>({
  super.key,
  required final String title,
  required final String message,
  required final String primaryLabel,
  required final T primaryValue,
  final String cancelLabel = 'Cancel',
  final String? secondaryLabel,
  final T? secondaryValue,
  final bool destructiveSecondary = false,
  final bool stackedActions = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final secondaryStyle = destructiveSecondary
        ? FilledButton.styleFrom(
            backgroundColor: AleraTokens.error,
            foregroundColor: AleraTokens.onError,
          )
        : null;
    final hasSecondary = secondaryLabel != null && secondaryValue != null;
    final primaryAction = FilledButton(
      onPressed: () => Navigator.of(context).pop(primaryValue),
      child: Text(primaryLabel, maxLines: 1, overflow: .ellipsis),
    );
    final secondaryAction = FilledButton(
      onPressed: () => Navigator.of(context).pop(secondaryValue as T),
      style: secondaryStyle,
      child: Text(secondaryLabel ?? '', maxLines: 1, overflow: .ellipsis),
    );
    final cancelAction = TextButton(
      onPressed: () => Navigator.of(context).pop(),
      child: Text(cancelLabel, maxLines: 1, overflow: .ellipsis),
    );
    return AleraDialog(
      maxWidth: 440,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space20),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          children: <Widget>[
            Text(title, style: theme.textTheme.titleMedium),
            const SizedBox(height: AleraTokens.space12),
            Text(
              message,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
            const SizedBox(height: AleraTokens.space20),
            if (stackedActions) ...<Widget>[
              SizedBox(width: .infinity, child: primaryAction),
              if (hasSecondary) ...<Widget>[
                const SizedBox(height: AleraTokens.space8),
                SizedBox(width: .infinity, child: secondaryAction),
              ],
              const SizedBox(height: AleraTokens.space8),
              SizedBox(width: .infinity, child: cancelAction),
            ] else ...<Widget>[
              if (hasSecondary) ...<Widget>[
                SizedBox(width: .infinity, child: secondaryAction),
                const SizedBox(height: AleraTokens.space8),
              ],
              Row(
                children: <Widget>[
                  Expanded(child: cancelAction),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(child: primaryAction),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }
}
