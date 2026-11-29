import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera_automations/alera_automations.dart';
import 'package:alera/src/features/automations/presentation/automation_tone.dart';
import 'package:alera/src/design_system/surfaces/alera_active_rail.dart';
import 'package:material_ui/material_ui.dart';

/// One run in a history list. Selecting it opens the run panel, which holds
/// every action, so the row itself stays a single tap target.
class const AutomationRunRow({
  required final AutomationRunRecord run,
  required final bool selected,
  required final VoidCallback onTap,
  final String? automationName,
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final status = automationRunStatusLabel(run);
    final theme = Theme.of(context);
    final started = run.startedAt ?? run.scheduledAt;
    final details = <String>[
      ?automationName,
      run.trigger == 'manual' ? 'Manual' : 'Scheduled',
      if (started != null) automationDateTimeLabel(started),
      if (run.finishedAt != null && started != null)
        automationShortDuration(run.finishedAt!.difference(started)),
      if (!run.isFinal && run.lastActivityAt != null)
        'Last activity ${automationRelativeTime(run.lastActivityAt!)}',
    ];
    return AleraActiveRail(
      active: selected,
      child: ListTile(
        dense: true,
        selected: selected,
        selectedTileColor: AleraActiveRail.selectedColor,
        onTap: onTap,
        title: Row(
          children: <Widget>[
            Text('#${run.number}', style: theme.textTheme.bodyMedium),
            const SizedBox(width: AleraTokens.space8),
            Flexible(child: AutomationStatusText(status: status)),
          ],
        ),
        subtitle: Column(
          crossAxisAlignment: .start,
          children: <Widget>[
            Text(
              details.join(' · '),
              maxLines: 1,
              overflow: .ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
            if (run.summary ?? run.error case final text?)
              Text(text, maxLines: 2, overflow: .ellipsis),
          ],
        ),
      ),
    );
  }
}
