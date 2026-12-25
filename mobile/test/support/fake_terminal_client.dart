import 'dart:async';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_panels.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';

import 'fake_pull_request_actions_client.dart';
import 'fake_workspace_files_client.dart';
import 'fake_workspace_lifecycle_client.dart';
import 'fake_workspace_panels_client.dart';

WorkspaceTabSummary fakeTab({
  required String id,
  required String title,
  String kind = 'terminal',
  String workspaceId = 'workspace-1',
  String? runtimeTitle,
  bool manualTitle = false,
  bool autoCloseOnSuccess = false,
  String? filePath,
}) {
  return WorkspaceTabSummary(
    id: id,
    workspaceId: workspaceId,
    kind: kind,
    title: title,
    payload: <String, Object?>{
      'terminalSessionId': 'session-$id',
      if (manualTitle) 'manualTitle': true,
      if (autoCloseOnSuccess) 'autoCloseOnSuccess': true,
      'filePath': ?filePath,
    },
    runtimeTitle: runtimeTitle,
  );
}

/// In-memory stand-in for the runtime gateway covering both the terminal and
/// workspace client surfaces. Records calls as readable strings.
class FakeTerminalClient
    with
        FakeWorkspaceFilesClient,
        FakeWorkspaceLifecycleClient,
        FakeWorkspacePanelsClient,
        FakePullRequestActionsClient
    implements
        MobileTerminalClient,
        MobileWorkspaceClient,
        MobileSharedCheckoutClient,
        MobileWorkspacePanelsClient {
  final StreamController<MobileRuntimeEvent> _events =
      StreamController<MobileRuntimeEvent>.broadcast();
  final StreamController<MobileTerminalOutputEvent> _output =
      StreamController<MobileTerminalOutputEvent>.broadcast();
  @override
  final List<String> calls = <String>[];

  /// The raw payload of each `writeTerminal`, for tests that care about the
  /// bytes and not just their count.
  final List<List<int>> writes = <List<int>>[];
  final List<({String tabId, int? cols, int? rows})> attachments =
      <({String tabId, int? cols, int? rows})>[];
  final List<Object> attachErrors = <Object>[];
  final List<Object> writeErrors = <Object>[];
  final List<Object> resizeErrors = <Object>[];
  Future<void>? attachCompletion;
  Future<void>? removeTabCompletion;
  Future<void>? terminateCompletion;
  List<int> attachmentSnapshot = const <int>[];

  /// The size the host says [attachmentSnapshot] was written at. Left null to
  /// stand in for a host that predates the field.
  int? attachmentSnapshotCols;
  int? attachmentSnapshotRows;
  List<WorkspaceTabSummary> tabs = <WorkspaceTabSummary>[];
  int _createdTabs = 0;

  void emitEvent(String name) {
    _events.add(MobileRuntimeEvent(name, const <String, Object?>{}));
  }

  void emitDriverChanged(String sessionId, String driverKind) {
    _events.add(
      MobileRuntimeEvent('terminalDriverChanged', <String, Object?>{
        'sessionId': sessionId,
        'driver': <String, Object?>{'kind': driverKind},
        'cols': 80,
        'rows': 24,
      }),
    );
  }

  void emitOutput(
    String sessionId,
    Uint8List data, {
    bool replacesScrollback = false,
  }) {
    _output.add(
      MobileTerminalOutputEvent(
        sessionId,
        data,
        replacesScrollback: replacesScrollback,
      ),
    );
  }

  void emitTerminalTitle({
    required String workspaceId,
    required String tabId,
    required String title,
  }) {
    _events.add(
      MobileRuntimeEvent('terminalTitleChanged', <String, Object?>{
        'sessionId': 'session-$tabId',
        'workspaceId': workspaceId,
        'tabId': tabId,
        'title': title,
      }),
    );
  }

  Future<void> dispose() async {
    await _events.close();
    await _output.close();
  }

  @override
  Stream<MobileRuntimeEvent> get events => _events.stream;

  @override
  Stream<MobileTerminalOutputEvent> get terminalOutput => _output.stream;

  @override
  bool supportsTerminalTitles = true;

  @override
  bool supportsTerminalRestart = true;

  /// Settable so a test can drive both the deferred-input path and the legacy
  /// single-write fallback.
  @override
  bool supportsDeferredTerminalInput = true;

  @override
  bool supportsWorkspaceMutations = true;

  @override
  bool supportsWorkspaceArchive = true;

  @override
  bool get supportsWorkspaceSidebarParity => true;

  @override
  bool get supportsTabRename => true;

  @override
  bool get supportsPromptWorkspaceCreation => true;

  @override
  bool supportsIdempotentAgentProfileLaunch = true;

  @override
  bool supportsPromptImageUpload = true;

  /// Fails the foreground connection probe, so a test can drive the branch
  /// that still needs a re-attach.
  Object? probeError;
  Future<void>? probeCompletion;
  int probeCount = 0;

  @override
  Future<void> probeConnection() async {
    probeCount += 1;
    calls.add('probeConnection');
    await probeCompletion;
    if (probeError != null) {
      throw probeError!;
    }
  }

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    return tabs;
  }

  @override
  Future<AgentProfileLaunchResult> launchAgentProfile({
    required String workspaceId,
    required String profileId,
    String prompt = '',
    required String clientMutationId,
  }) async {
    final result = await super.launchAgentProfile(
      workspaceId: workspaceId,
      profileId: profileId,
      prompt: prompt,
      clientMutationId: clientMutationId,
    );
    if (!tabs.any((tab) => tab.id == result.tabId)) {
      tabs = <WorkspaceTabSummary>[
        ...tabs,
        fakeTab(id: result.tabId, title: profileId, workspaceId: workspaceId),
      ];
    }
    return result;
  }

  @override
  Future<MobileTerminalSession> createTerminal(
    String workspaceId, {
    String? title,
    int cols = defaultTerminalCols,
    int rows = defaultTerminalRows,
    bool autoCloseOnSuccess = false,
  }) async {
    calls.add('create $workspaceId $title');
    _createdTabs += 1;
    final tab = fakeTab(
      id: 'created-$_createdTabs',
      title: title ?? 'Terminal',
      workspaceId: workspaceId,
      autoCloseOnSuccess: autoCloseOnSuccess,
    );
    tabs = <WorkspaceTabSummary>[...tabs, tab];
    return MobileTerminalSession(
      tab: tab,
      attachment: MobileTerminalAttachment(
        sessionId: tab.terminalSessionId,
        created: true,
        running: true,
        snapshot: const <int>[],
      ),
    );
  }

  @override
  Future<MobileTerminalSession> attachTerminal(
    String tabId, {
    int? cols,
    int? rows,
    bool observe = false,
  }) async {
    calls.add(observe ? 'observe $tabId' : 'attach $tabId');
    attachments.add((tabId: tabId, cols: cols, rows: rows));
    await attachCompletion;
    if (attachErrors.isNotEmpty) {
      throw attachErrors.removeAt(0);
    }
    final tab = tabs.firstWhere((tab) => tab.id == tabId);
    return MobileTerminalSession(
      tab: tab,
      attachment: MobileTerminalAttachment(
        sessionId: tab.terminalSessionId,
        created: false,
        running: true,
        snapshot: attachmentSnapshot,
        snapshotCols: attachmentSnapshotCols,
        snapshotRows: attachmentSnapshotRows,
      ),
    );
  }

  @override
  Future<MobileTerminalSession> restartTerminal(
    String tabId, {
    String? sessionId,
    int cols = defaultTerminalCols,
    int rows = defaultTerminalRows,
  }) async {
    calls.add('restart $tabId');
    final tab = tabs.firstWhere((tab) => tab.id == tabId);
    return MobileTerminalSession(
      tab: tab,
      attachment: MobileTerminalAttachment(
        sessionId: sessionId ?? tab.terminalSessionId,
        created: true,
        running: true,
        snapshot: const <int>[],
      ),
    );
  }

  @override
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async {
    calls.add(
      'write $sessionId ${bytes.length} '
      'paste=$bracketedPaste enter=$deferredEnter',
    );
    if (writeErrors.isNotEmpty) {
      throw writeErrors.removeAt(0);
    }
    writes.add(bytes);
  }

  @override
  Future<void> resizeTerminal(String sessionId, int cols, int rows) async {
    calls.add('resize $sessionId $cols $rows');
    if (resizeErrors.isNotEmpty) {
      throw resizeErrors.removeAt(0);
    }
  }

  @override
  Future<void> detachTerminal(String sessionId) async {
    calls.add('detach $sessionId');
  }

  @override
  Future<void> terminateSession(String sessionId) async {
    calls.add('terminate $sessionId');
    await terminateCompletion;
  }

  @override
  Future<void> removeTab(String tabId) async {
    calls.add('removeTab $tabId');
    await removeTabCompletion;
    tabs = <WorkspaceTabSummary>[
      for (final tab in tabs)
        if (tab.id != tabId) tab,
    ];
  }

  @override
  Future<WorkspaceTabSummary> renameTab(String tabId, String title) async {
    calls.add('renameTab $tabId $title');
    final current = tabs.firstWhere((tab) => tab.id == tabId);
    final renamed = WorkspaceTabSummary(
      id: current.id,
      workspaceId: current.workspaceId,
      kind: current.kind,
      title: title,
      payload: <String, Object?>{...current.payload, 'manualTitle': true},
      runtimeTitle: current.runtimeTitle,
    );
    tabs = <WorkspaceTabSummary>[
      for (final tab in tabs)
        if (tab.id == tabId) renamed else tab,
    ];
    return renamed;
  }
}
