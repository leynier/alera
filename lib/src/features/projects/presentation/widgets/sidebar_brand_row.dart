import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/core/build_flavor.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/icons/alera_logo.dart';
import 'package:alera/src/features/app_menu/presentation/alera_app_menu_scope.dart';
import 'package:material_ui/material_ui.dart';

class const SidebarBrandRow({
  super.key,
  required final bool collapsed,
  required final VoidCallback onToggleCollapsed,
  this.onAddProject,
  this.onGoHome,
}) extends StatelessWidget {
  /// Optional add-project handler. The expanded workbench sidebar moves this
  /// action to the footer, while older callers can still wire it here.
  final VoidCallback? onAddProject;

  /// Leaves the active workspace for the welcome dashboard. Only the expanded
  /// header shows it; a null handler hides the button.
  final VoidCallback? onGoHome;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final toggle = AleraIconButton(
      tooltip: collapsed ? 'Expand Sidebar' : 'Collapse Sidebar',
      onPressed: onToggleCollapsed,
      icon: collapsed ? AleraIcons.sidebarToggle : AleraIcons.sidebarToggle,
    );
    if (collapsed) {
      return SizedBox(
        height: AleraTokens.sidebarHeaderHeight,
        child: Align(alignment: Alignment.centerRight, child: toggle),
      );
    }
    return Container(
      height: AleraTokens.sidebarHeaderHeight,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
      child: Row(
        children: <Widget>[
          // The brand group takes the slack itself; a Spacer beside the
          // Flexible name would split the slack and strand the actions
          // mid-row.
          Expanded(
            child: Row(
              children: <Widget>[
                const AleraLogo(size: AleraTokens.logoSm),
                const SizedBox(width: AleraTokens.space8),
                // The logo leaves the name less room, so it yields first when
                // the sidebar is dragged toward its minimum width.
                Flexible(
                  child: Text(
                    kAleraAppName,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: AleraTokens.foreground,
                      fontWeight: .w600,
                    ),
                  ),
                ),
                const SizedBox(width: AleraTokens.space4),
                const AleraAppMenuButton(),
              ],
            ),
          ),
          const SizedBox(width: AleraTokens.space4),
          if (onAddProject != null) ...<Widget>[
            AleraIconButton(
              tooltip: 'Add Project',
              onPressed: onAddProject!,
              icon: AleraIcons.newFolder,
            ),
            const SizedBox(width: AleraTokens.space4),
          ],
          if (onGoHome != null) ...<Widget>[
            AleraIconButton(
              tooltip: 'Home',
              onPressed: onGoHome,
              icon: AleraIcons.home,
            ),
            const SizedBox(width: AleraTokens.space4),
          ],
          toggle,
        ],
      ),
    );
  }
}
