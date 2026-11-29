import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/surfaces/alera_active_rail.dart';
import 'package:material_ui/material_ui.dart';

/// A keyboard-accessible ledger row that grows with text instead of clipping it.
class AleraActivityRow extends StatelessWidget {
  const AleraActivityRow({
    super.key,
    required this.title,
    required this.subtitle,
    required this.onPressed,
    this.metadata,
    this.selected = false,
    this.statusColor = AleraTokens.foregroundMuted,
    this.trailing,
  });
  final String title;
  final String subtitle;
  final String? metadata;
  final bool selected;
  final Color statusColor;
  final VoidCallback onPressed;

  /// Short muted note at the trailing edge of the title, such as `2h ago`.
  final String? trailing;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    selected: selected,
    child: AleraActiveRail(
      active: selected,
      child: Material(
        color: selected ? AleraActiveRail.selectedColor : AleraTokens.surface,
        child: InkWell(
          onTap: onPressed,
          child: Container(
            decoration: const BoxDecoration(
              border: Border(
                bottom: BorderSide(color: AleraTokens.borderSubtle),
              ),
            ),
            padding: const EdgeInsets.all(AleraTokens.space12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                LayoutBuilder(
                  builder: (context, constraints) => Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: Text(
                          title,
                          maxLines: 3,
                          overflow: TextOverflow.ellipsis,
                          style: Theme.of(context).textTheme.bodyMedium,
                        ),
                      ),
                      if (trailing != null) ...[
                        const SizedBox(width: AleraTokens.space8),
                        // Capped at a third of the row, so a long note
                        // ellipsizes before the title becomes unreadable,
                        // while a short one leaves the title the rest.
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            maxWidth: constraints.maxWidth / 3,
                          ),
                          child: Text(
                            trailing!,
                            maxLines: 1,
                            softWrap: false,
                            overflow: TextOverflow.ellipsis,
                            style: Theme.of(context).textTheme.labelSmall
                                ?.copyWith(color: AleraTokens.foregroundMuted),
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
                const SizedBox(height: AleraTokens.space4),
                Text(
                  subtitle,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelSmall
                      ?.copyWith(color: statusColor),
                ),
                if (metadata != null) ...[
                  const SizedBox(height: AleraTokens.space4),
                  Text(
                    metadata!,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: AleraTokens.monoCompactStyle,
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    ),
  );
}
