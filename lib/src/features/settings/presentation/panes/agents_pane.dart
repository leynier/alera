import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/presentation/panes/alera_agent_profiles_skill_control.dart';
import 'package:alera/src/features/settings/presentation/panes/alera_all_skills_control.dart';
import 'package:alera/src/features/settings/presentation/panes/alera_automations_skill_control.dart';
import 'package:alera/src/features/settings/presentation/panes/agents_cli_skill_control.dart';
import 'package:alera/src/features/settings/presentation/panes/alera_orchestration_skill_control.dart';
import 'package:alera/src/features/settings/presentation/rows/settings_rows.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Agent integration preferences: core and extra Alera skills, per-agent
/// status hooks, and agent-driven behavior toggles.
class const AgentsSettingsPane({
  super.key,
  required final AgentSettings agents,
  final Map<String, GlobalKey> groupKeys = const <String, GlobalKey>{},
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final controller = ref.read(settingsControllerProvider.notifier);
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        KeyedSubtree(
          key: groupKeys['cliSkill'],
          child: const AleraSettingsGroup(
            title: 'Alera CLI And Skills',
            description:
                'Register the CLI command and install agent instructions.',
            children: <Widget>[
              AleraSettingRow(
                title: 'Alera CLI Command',
                description: 'Register the Alera command on PATH for terminals and agents.',
                controlWidth: 360,
                child: AleraCliRegistrationControl(),
              ),
              AleraSettingRow(
                title: 'All Alera Skills',
                description: 'Install or update CLI, orchestration and automations skills. Reapplies selected status hooks.',
                controlWidth: 360,
                child: AleraAllSkillsControl(),
              ),
              AleraSettingRow(
                title: 'Alera CLI Skill',
                description: 'Install the Codex skill that teaches agents to use the Alera CLI.',
                controlWidth: 360,
                child: AleraCliSkillControl(),
              ),
              AleraSettingRow(
                title: 'Alera Orchestration Skill',
                description: 'Install or update orchestration and reapply selected status hooks.',
                controlWidth: 360,
                child: AleraOrchestrationSkillControl(),
              ),
              AleraSettingRow(
                title: 'Alera Automations Skill',
                description: 'Install the skill that teaches agents to create and manage scheduled automations.',
                controlWidth: 360,
                child: AleraAutomationsSkillControl(),
              ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.space16),
        KeyedSubtree(
          key: groupKeys['extraSkills'],
          child: const AleraSettingsGroup(
            title: 'Extra Skills',
            description:
                'Install optional skills for specialized Alera workflows.',
            children: <Widget>[
              AleraSettingRow(
                title: 'Agent Profiles Skill',
                description: 'Research models and design, manage, and validate quota-aware Agent Profiles.',
                controlWidth: 360,
                child: AleraAgentProfilesSkillControl(),
              ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.space16),
        KeyedSubtree(
          key: groupKeys['hooks'],
          child: AleraSettingsGroup(
            title: 'Status Hooks',
            description: 'Managed hooks let terminal tabs show agent state.',
            children: <Widget>[
              SettingsSwitchRow(
                title: 'Codex Hooks',
                description: 'Install Alera-managed Codex hooks in the user Codex config. Disable to remove only Alera-managed entries.',
                value: agents.agentStatusHooks.codex,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.codex, value),
              ),
              SettingsSwitchRow(
                title: 'Claude Code Hooks',
                description: 'Install Alera-managed Claude Code hooks in ~/.claude/settings.json. Disable to remove only Alera-managed entries.',
                value: agents.agentStatusHooks.claude,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.claude, value),
              ),
              SettingsSwitchRow(
                title: 'GitHub Copilot Hooks',
                description: 'Install Alera-managed GitHub Copilot hooks in a dedicated global file. Disable to remove that file.',
                value: agents.agentStatusHooks.copilot,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.copilot, value),
              ),
              SettingsSwitchRow(
                title: 'Cursor Hooks',
                description: 'Install Alera-managed Cursor hooks in ~/.cursor/hooks.json. Disable to remove only Alera-managed entries.',
                value: agents.agentStatusHooks.cursor,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.cursor, value),
              ),
              SettingsSwitchRow(
                title: 'Antigravity Hooks',
                description: 'Install Alera-managed Antigravity hooks for the agy CLI. Disable to remove only Alera-managed hook entries.',
                value: agents.agentStatusHooks.agy,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.agy, value),
              ),
              SettingsSwitchRow(
                title: 'OpenCode Hooks',
                description: 'Install the Alera OpenCode status plugin in the user OpenCode config. It serves both OpenCode v1 and OpenCode 2. Disable to remove only the Alera plugin file.',
                value: agents.agentStatusHooks.opencode,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.opencode, value),
              ),
              SettingsSwitchRow(
                title: 'Pi Hooks',
                description: 'Install the Alera Pi status extension in the user Pi config. Disable to remove only the Alera extension file.',
                value: agents.agentStatusHooks.pi,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.pi, value),
              ),
              SettingsSwitchRow(
                title: 'Amp Hooks',
                description: 'Install the Alera Amp status plugin in the user Amp config. Disable to remove only the Alera plugin file.',
                value: agents.agentStatusHooks.amp,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.amp, value),
              ),
              SettingsSwitchRow(
                title: 'Grok Build Hooks',
                description: 'Install Alera-managed Grok Build hooks in a dedicated global file. Disable to remove that file.',
                value: agents.agentStatusHooks.grok,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.grok, value),
              ),
              SettingsSwitchRow(
                title: 'fx Status',
                description: 'Receive fx lifecycle state through its built-in local Herdr integration on macOS and Linux.',
                value: agents.agentStatusHooks.fx,
                onChanged: (value) =>
                    controller.setAgentStatusHookEnabled(.fx, value),
              ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.space16),
        KeyedSubtree(
          key: groupKeys['behavior'],
          child: AleraSettingsGroup(
            title: 'Behavior',
            description: 'How Alera reacts while agents are running.',
            children: <Widget>[
              SettingsSwitchRow(
                title: 'Show Tab Titles in Sidebar',
                description: 'Use each agent tab title under a workspace instead of the latest activity.',
                value: agents.showTabTitlesInSidebar,
                onChanged: (value) =>
                    controller.setShowTabTitlesInSidebar(value),
              ),
              AleraSettingRow(
                title: 'Screen Reader Announcements',
                description: 'What a screen reader hears while an agent chat works: when a turn starts, waits and ends, also each message the agent writes and keeps working after, or also each step.',
                child: Align(
                  alignment: Alignment.centerRight,
                  child: SizedBox(
                    width: 200,
                    child:
                        AleraDropdownField<AgentChatScreenReaderAnnouncements>(
                          key: const ValueKey<String>(
                            'settings-screen-reader-announcements',
                          ),
                          value: agents.screenReaderAnnouncements,
                          entries:
                              <
                                AleraDropdownFieldEntry<
                                  AgentChatScreenReaderAnnouncements
                                >
                              >[
                                for (final level
                                    in AgentChatScreenReaderAnnouncements
                                        .values)
                                  AleraDropdownFieldEntry<
                                    AgentChatScreenReaderAnnouncements
                                  >(
                                    value: level,
                                    label: switch (level) {
                                      AgentChatScreenReaderAnnouncements
                                          .status =>
                                        'Status Only',
                                      AgentChatScreenReaderAnnouncements
                                          .messages =>
                                        'Status and Messages',
                                      AgentChatScreenReaderAnnouncements
                                          .everything =>
                                        'Everything',
                                    },
                                  ),
                              ],
                          onChanged: controller.setScreenReaderAnnouncements,
                        ),
                  ),
                ),
              ),
              SettingsSwitchRow(
                title: 'Agent Status Notifications',
                description: 'Show native notifications when an agent needs attention. Bursts are grouped into one notification.',
                value: agents.agentStatusNotificationsEnabled,
                onChanged: (value) =>
                    controller.setAgentStatusNotificationsEnabled(value),
              ),
              SettingsSwitchRow(
                title: 'Agent Finished Notifications',
                description: 'Also notify when an agent finishes. Most agents report the end of a turn, not the end of a task, so this notifies on every reply.',
                value: agents.agentStatusFinishedNotificationsEnabled,
                onChanged: (value) => controller
                    .setAgentStatusFinishedNotificationsEnabled(value),
              ),
              SettingsSwitchRow(
                title: 'Keep Computer Awake While Agents Are Working',
                description: _agentAwakeSettingDescription(
                  Theme.of(context).platform,
                ),
                value: agents.keepComputerAwakeWhileAgentsWork,
                onChanged: (value) =>
                    controller.setKeepComputerAwakeWhileAgentsWork(value),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

String _agentAwakeSettingDescription(TargetPlatform platform) {
  if (platform == TargetPlatform.windows) {
    return 'Keeps this computer and display awake while agents are working. Lid-close behavior follows this device\'s power settings.';
  }
  return 'Keeps this computer and display awake while agents are working. Alera also asks this device to stay awake when the lid is closed, subject to its power policy.';
}
