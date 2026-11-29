import 'package:alera/src/features/settings/presentation/settings_sections.dart';
import 'package:alera/src/features/settings/presentation/settings_search_entry_catalog.dart';
import 'package:alera/src/features/settings/presentation/settings_search_entries_pull_requests.dart';
import 'package:alera/src/features/settings/presentation/settings_search_entries_reading_diff.dart';

final List<SettingsSearchEntry>
applicationSearchEntries = buildSettingsSearchEntryCatalog(const {
  'storage': {
    'Workspace Directory': SettingsSearchEntryDetails(
      description: 'Where new linked workspaces are created on disk.',
      keywords: <String>['worktree', 'folder', 'location', 'path'],
    ),
  },
  'safety': {
    'Confirm Project Removal': SettingsSearchEntryDetails(
      description: 'Ask before unregistering a project.',
      keywords: <String>['safety', 'destructive', 'remove', 'delete'],
    ),
    'Confirm Workspace Removal': SettingsSearchEntryDetails(
      description: 'Ask before removing a workspace worktree.',
      keywords: <String>['safety', 'destructive', 'remove', 'delete'],
    ),
    'Delete Agent Sessions With Workspace': SettingsSearchEntryDetails(
      description:
          'Delete local agent conversations when a workspace is removed.',
      keywords: <String>[
        'safety',
        'destructive',
        'remove',
        'delete',
        'sessions',
        'conversations',
        'history',
        'claude',
        'codex',
      ],
    ),
  },
  'desktop': {
    'New Workspace Tools': SettingsSearchEntryDetails(
      description:
          'Choose which tools open, and in what order, for new workspaces.',
      keywords: <String>[
        'tools',
        'tabs',
        'order',
        'explorer',
        'search',
        'source control',
        'pull request',
        'workspace',
        'panel',
      ],
    ),
    'Show Tray Icon': SettingsSearchEntryDetails(
      description: 'Keep Alera in the menu extra, notification area, or Ubuntu status bar.',
      keywords: <String>[
        'tray',
        'status bar',
        'menu extra',
        'notification area',
        'appindicator',
        'hide',
        'close',
      ],
    ),
    'Show Dock Badge': SettingsSearchEntryDetails(
      description:
          'Show how many agents are waiting for review on the Dock or taskbar.',
      keywords: <String>[
        'dock',
        'taskbar',
        'badge',
        'count',
        'attention',
        'review',
        'ubuntu',
      ],
    ),
    'Show Tray Badge': SettingsSearchEntryDetails(
      description:
          'Draw how many agents are waiting for review onto the tray icon.',
      keywords: <String>[
        'tray',
        'badge',
        'count',
        'number',
        'attention',
        'review',
        'status bar',
        'linux',
      ],
    ),
  },
  ...pullRequestApplicationSearchGroups,
  'runtime': {
    'Keep Computer Awake': SettingsSearchEntryDetails(
      description:
          'Prevent idle sleep and display sleep while Alera is running.',
      keywords: <String>[
        'keep-alive',
        'awake',
        'sleep',
        'caffeinate',
        'display',
        'idle',
        'power',
      ],
    ),
    'Keep Runtime Open When App Quits': SettingsSearchEntryDetails(
      description: 'Leave the app-launched sidecar running after a clean quit.',
      keywords: <String>[
        'host',
        'sidecar',
        'lifecycle',
        'quit',
        'shutdown',
        'leave',
      ],
    ),
    'Empty Host Shutdown': SettingsSearchEntryDetails(
      description:
          'Stop the terminal host after the app closes with no sessions.',
      keywords: <String>['host', 'sidecar', 'lifetime', 'timeout'],
    ),
    'Detached Session Shutdown': SettingsSearchEntryDetails(
      description:
          'Stop detached running terminal sessions after the app stays closed.',
      keywords: <String>['host', 'sidecar', 'session', 'timeout'],
    ),
  },
  'diagnostics': {
    'Open Logs Folder': SettingsSearchEntryDetails(
      description: 'Show the folder holding the app log files.',
      keywords: <String>['log', 'logs', 'diagnostics', 'debug', 'folder'],
    ),
    'Export Diagnostics': SettingsSearchEntryDetails(
      description: 'Save app and runtime logs with version details as a zip.',
      keywords: <String>[
        'log',
        'logs',
        'diagnostics',
        'export',
        'bundle',
        'report',
        'zip',
      ],
    ),
    'Log Level': SettingsSearchEntryDetails(
      description: 'How much detail is written to the log files.',
      keywords: <String>['log', 'verbose', 'debug', 'diagnostics'],
    ),
    'Send Crash Reports': SettingsSearchEntryDetails(
      description: 'Send crashes to Sentry, an external service.',
      keywords: <String>['crash', 'sentry', 'telemetry', 'report', 'error'],
    ),
  },
  'updates': {
    'Updates': SettingsSearchEntryDetails(
      description: 'Check desktop releases for this platform.',
      keywords: <String>['release', 'download', 'version'],
    ),
  },
  'support': {
    'Star Alera on GitHub': SettingsSearchEntryDetails(
      description: 'Show your support for the project.',
      keywords: <String>['support', 'github', 'star'],
    ),
  },
});

final List<SettingsSearchEntry>
agentsSearchEntries = buildSettingsSearchEntryCatalog(const {
  'cliSkill': {
    'All Alera Skills': SettingsSearchEntryDetails(
      description: 'Install or update every core Alera agent skill.',
      keywords: <String>[
        'all',
        'install',
        'update',
        'skills',
        'orchestration',
        'automations',
      ],
    ),
    'Alera CLI Skill': SettingsSearchEntryDetails(
      description: 'Install agent instructions for the Alera CLI.',
      keywords: <String>['codex', 'skill', 'cli', 'agent', 'workspace'],
    ),
    'Alera Automations Skill': SettingsSearchEntryDetails(
      description: 'Install agent instructions for Alera automations.',
      keywords: <String>[
        'automation',
        'schedule',
        'cron',
        'skill',
        'agent',
        'recurring',
      ],
    ),
    'Alera Orchestration Skill': SettingsSearchEntryDetails(
      description: 'Install agent instructions for Alera orchestration.',
      keywords: <String>[
        'orchestration',
        'skill',
        'agent',
        'handoff',
        'task',
        'dispatch',
      ],
    ),
  },
  'extraSkills': {
    'Agent Profiles Skill': SettingsSearchEntryDetails(
      description:
          'Install specialized instructions for Agent Profile catalogs.',
      keywords: <String>[
        'agent profile',
        'managed',
        'model',
        'quota',
        'routing',
        'smoke test',
        'skill',
      ],
    ),
  },
  'hooks': {
    'Codex Hooks': SettingsSearchEntryDetails(
      description:
          'Install Alera-managed Codex hooks in the user Codex config.',
      keywords: <String>['codex', 'agent', 'status', 'hooks'],
    ),
    'Claude Code Hooks': SettingsSearchEntryDetails(
      description:
          'Install Alera-managed Claude Code hooks in the user settings file.',
      keywords: <String>['claude', 'agent', 'status', 'hooks'],
    ),
    'GitHub Copilot Hooks': SettingsSearchEntryDetails(
      description: 'Install Alera-managed GitHub Copilot hooks in a dedicated global file.',
      keywords: <String>['copilot', 'github', 'agent', 'status', 'hooks'],
    ),
    'Cursor Hooks': SettingsSearchEntryDetails(
      description:
          'Install Alera-managed Cursor hooks in the user Cursor config.',
      keywords: <String>['cursor', 'agent', 'status', 'hooks', 'cli'],
    ),
    'Antigravity Hooks': SettingsSearchEntryDetails(
      description: 'Install managed Antigravity hooks for the agy CLI.',
      keywords: <String>['antigravity', 'agy', 'agent', 'status', 'hooks'],
    ),
    'OpenCode Hooks': SettingsSearchEntryDetails(
      description: 'Install managed OpenCode status plugin.',
      keywords: <String>[
        'opencode',
        'opencode2',
        'agent',
        'status',
        'hooks',
        'plugin',
        'v2',
      ],
    ),
    'Pi Hooks': SettingsSearchEntryDetails(
      description: 'Install managed Pi status extension.',
      keywords: <String>['pi', 'agent', 'status', 'hooks', 'extension'],
    ),
    'Amp Hooks': SettingsSearchEntryDetails(
      description:
          'Install the Alera Amp status plugin in the user Amp config.',
      keywords: <String>['amp', 'agent', 'status', 'hooks', 'plugin'],
    ),
    'Grok Build Hooks': SettingsSearchEntryDetails(
      description: 'Install managed Grok Build status hooks.',
      keywords: <String>['grok', 'xai', 'agent', 'status', 'hooks'],
    ),
  },
  'behavior': {
    'Show Tab Titles in Sidebar': SettingsSearchEntryDetails(
      description: 'Use each agent tab title under a workspace instead of the latest activity.',
      keywords: <String>[
        'tab',
        'title',
        'sidebar',
        'workspace',
        'agent',
        'regenerate',
      ],
    ),
    'Screen Reader Announcements': SettingsSearchEntryDetails(
      description: 'What a screen reader hears while an agent chat works.',
      keywords: <String>[
        'accessibility',
        'screen reader',
        'voiceover',
        'narrator',
        'announce',
        'chat',
      ],
    ),
    'Agent Status Notifications': SettingsSearchEntryDetails(
      description: 'Show native notifications when agents need attention.',
      keywords: <String>[
        'codex',
        'claude',
        'copilot',
        'cursor',
        'antigravity',
        'agy',
        'opencode',
        'pi',
        'amp',
        'grok',
        'agent',
        'status',
        'notification',
      ],
    ),
    'Agent Finished Notifications': SettingsSearchEntryDetails(
      description: 'Also notify when an agent finishes a turn.',
      keywords: <String>[
        'agent',
        'status',
        'notification',
        'finished',
        'done',
        'turn',
      ],
    ),
    'Keep Computer Awake While Agents Are Working': SettingsSearchEntryDetails(
      description: 'Keep this computer and display awake during agent work.',
      keywords: <String>[
        'awake',
        'sleep',
        'power',
        'agent',
        'working',
        'lid',
        'display',
      ],
    ),
  },
});

const List<SettingsSearchEntry> keyboardSearchEntries = <SettingsSearchEntry>[
  SettingsSearchEntry(
    title: 'Keyboard Shortcuts',
    description: 'View and remap app-wide key bindings.',
    keywords: <String>['shortcut', 'hotkey', 'keybinding', 'binding', 'keymap'],
  ),
  SettingsSearchEntry(
    title: 'Terminal Shortcut Behavior',
    description:
        'Choose whether app shortcuts win while a terminal is '
        'focused.',
    keywords: <String>['app first', 'terminal first', 'policy'],
  ),
];

const List<SettingsSearchEntry> editorSearchEntries = <SettingsSearchEntry>[
  SettingsSearchEntry(
    title: 'Theme Preset',
    description: 'Syntax highlighting theme used by editor tabs.',
    keywords: <String>['syntax', 'highlight', 'highlighting', 'color', 'code'],
  ),
  SettingsSearchEntry(
    title: 'Tab Size',
    description: 'Spaces inserted when pressing tab in editor tabs.',
    keywords: <String>['indent', 'indentation', 'spaces', 'code'],
  ),
  SettingsSearchEntry(
    title: 'Autosave',
    description: 'Automatically save dirty editor tabs after a pause.',
    keywords: <String>['save', 'automatic', 'idle', 'file', 'changes'],
  ),
  SettingsSearchEntry(
    title: 'Autosave Delay',
    description: 'Idle time before saving editor changes.',
    keywords: <String>['save', 'automatic', 'debounce', 'seconds'],
  ),
];

const List<SettingsSearchEntry> aiAssistSearchEntries = <SettingsSearchEntry>[
  SettingsSearchEntry(
    title: 'AI Assist',
    description: 'Run short local CLI or OpenCode Go jobs for source control, workspace identity, and speech.',
    keywords: <String>[
      'ai',
      'assist',
      'commit',
      'pull request',
      'branch',
      'go',
    ],
    groupId: 'generation',
  ),
  SettingsSearchEntry(
    title: 'AI Assist Agent',
    description: 'Choose the provider used for AI Assist jobs.',
    keywords: <String>[
      'codex',
      'claude',
      'copilot',
      'cursor',
      'antigravity',
      'agy',
      'opencode',
      'opencode go',
      'go',
      'chatgpt',
      'pi',
      'amp',
      'custom',
    ],
    groupId: 'generation',
  ),
  SettingsSearchEntry(
    title: 'Clarify Error Messages',
    description: 'Rewrite error notifications with AI Assist, falling back to the original error.',
    keywords: <String>[
      'error',
      'errors',
      'explain',
      'clarify',
      'notification',
      'toast',
    ],
    groupId: 'generation',
  ),
  SettingsSearchEntry(
    title: 'ChatGPT Account',
    description:
        'Connect, switch, or sign out of ChatGPT accounts for AI Assist.',
    keywords: <String>[
      'chatgpt',
      'openai',
      'account',
      'sign in',
      'sign out',
      'plan',
      'usage',
    ],
    groupId: 'chatgpt',
  ),
  SettingsSearchEntry(
    title: 'AI Assist Commit Messages',
    description: 'Choose the agent, model, reasoning and instructions for commit messages.',
    keywords: <String>[
      'prompt',
      'instructions',
      'commit message',
      'agent',
      'model',
      'reasoning',
      'override',
      'inherit',
    ],
    groupId: 'commitMessage',
  ),
  SettingsSearchEntry(
    title: 'AI Assist Pull Request Details',
    description: 'Choose the agent, model, reasoning and instructions for pull request details.',
    keywords: <String>[
      'prompt',
      'instructions',
      'agent',
      'model',
      'reasoning',
      'inherit',
      'override',
      'pull request',
      'pr',
    ],
    groupId: 'pullRequestDetails',
  ),
  SettingsSearchEntry(
    title: 'AI Assist Agent Titles',
    description: 'Configure automatic conversation titles, provider, model and instructions.',
    keywords: <String>[
      'title',
      'name',
      'rename',
      'regenerate',
      'automatic',
      'prompt',
    ],
    groupId: 'agentTitle',
  ),
  ...readingDiffSearchEntries,
  SettingsSearchEntry(
    title: 'AI Assist Workspace Identity',
    description: 'Choose the agent, model, reasoning and instructions for workspace identity.',
    keywords: <String>[
      'prompt',
      'instructions',
      'agent',
      'model',
      'reasoning',
      'inherit',
      'override',
      'workspace identity',
    ],
    groupId: 'workspaceIdentity',
  ),
];
