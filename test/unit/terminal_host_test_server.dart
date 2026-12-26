part of 'terminal_host_client_test.dart';

const String _runtimeMutationBusyMessage =
    'A runtime mutation is in progress. Wait for it to finish and retry.';

final class _TerminalHostTestServer._(
  final ServerSocket _server, {
  final String? errorForType,
  final String? closeForType,
  final String? closeAfterResponseForType,
  final Future<void> Function(String type)? beforeResponse,
  final Map<String, Object?>? statusPayload,
  final bool negotiateBinaryFrames = false,
  final String? _runtimeMutationBusyForType,
  int runtimeMutationBusyResponses = 0,
}) {
  this : _remainingRuntimeMutationBusyResponses = runtimeMutationBusyResponses;

  static Future<_TerminalHostTestServer> start({
    String? errorForType,
    String? closeForType,
    String? closeAfterResponseForType,
    Future<void> Function(String type)? beforeResponse,
    Map<String, Object?>? statusPayload,
    bool negotiateBinaryFrames = false,
    String? runtimeMutationBusyForType,
    int runtimeMutationBusyResponses = 0,
  }) async {
    final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final server = _TerminalHostTestServer._(
      socket,
      errorForType: errorForType,
      closeForType: closeForType,
      closeAfterResponseForType: closeAfterResponseForType,
      beforeResponse: beforeResponse,
      statusPayload: statusPayload,
      negotiateBinaryFrames: negotiateBinaryFrames,
      runtimeMutationBusyForType: runtimeMutationBusyForType,
      runtimeMutationBusyResponses: runtimeMutationBusyResponses,
    );
    server._sub = socket.listen(server._accept, onError: (_) {});
    return server;
  }

  int _remainingRuntimeMutationBusyResponses;
  final List<Map<String, Object?>> requests = <Map<String, Object?>>[];
  StreamSubscription<Socket>? _sub;
  Socket? _client;
  final Set<Socket> _clients = <Socket>{};
  String token = 'existing-token';
  Map<String, Object?> helloPayload = {};
  int acceptedConnections = 0;
  bool _binaryFrames = false;

  bool get usingBinaryFrames => _binaryFrames;

  int get port => _server.port;

  List<String> get requestTypes {
    return <String>[for (final request in requests) request['type']! as String];
  }

  Map<String, Object?> payloadFor(String type) {
    return requests
        .where((request) => request['type'] == type)
        .map((request) => request['payload']! as Map<String, Object?>)
        .last;
  }

  List<Map<String, Object?>> payloadsFor(String type) {
    return <Map<String, Object?>>[
      for (final request in requests)
        if (request['type'] == type)
          request['payload']! as Map<String, Object?>,
    ];
  }

  void _accept(Socket socket) {
    acceptedConnections += 1;
    _client = socket;
    _clients.add(socket);
    unawaited(
      socket.done.then<void>(
        (_) => _clients.remove(socket),
        onError: (Object _, StackTrace _) => _clients.remove(socket),
      ),
    );
    socket
        .cast<List<int>>()
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(
          (line) => unawaited(_handleLine(socket, line).catchError((_) {})),
          onError: (_) {},
        );
  }

  Future<void> _handleLine(Socket socket, String line) async {
    final request = Map<String, Object?>.from(jsonDecode(line) as Map);
    final payload = Map<String, Object?>.from(request['payload'] as Map);
    request['payload'] = payload;
    requests.add(request);
    final id = request['id'] as int;
    final type = request['type'] as String;
    await beforeResponse?.call(type);
    if (type == 'hello') {
      // Mirrors the host: the response goes out as a line, and only the bytes
      // after it are framed. The client must not switch any earlier.
      final accepted = negotiateBinaryFrames && payload['binaryFrames'] == true;
      socket.writeln(
        jsonEncode(<String, Object?>{
          'id': id,
          'ok': true,
          'payload': helloPayload,
          if (accepted) 'binaryFrames': true,
        }),
      );
      if (accepted) {
        // Mirrors the host: a sentinel line, then frames. The reader flips on
        // seeing it, so nothing has to signal the switch out of band.
        socket.writeln(
          jsonEncode(<String, Object?>{
            'event': terminalHostBinaryFramesEnabledLine,
            'payload': const <String, Object?>{},
          }),
        );
      }
      _binaryFrames = accepted;
      return;
    }
    if (type == closeForType) {
      socket.destroy();
      return;
    }
    if (type == _runtimeMutationBusyForType &&
        _remainingRuntimeMutationBusyResponses > 0) {
      _remainingRuntimeMutationBusyResponses -= 1;
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': false,
        'error': _runtimeMutationBusyMessage,
      });
      return;
    }
    if (type == errorForType) {
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': false,
        'error': '$type failed',
      });
      return;
    }
    if (type == 'status.get' && statusPayload != null) {
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': true,
        'payload': statusPayload,
      });
      if (type == closeAfterResponseForType) {
        await socket.flush();
        socket.destroy();
      }
      return;
    }
    if (type == 'createOrAttach' || type == 'terminal.restart') {
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': true,
        'payload': <String, Object?>{
          'sessionId': 'session-1',
          'created': true,
          'running': true,
          'snapshotBase64': encodeTerminalHostBytes(<int>[65, 66]),
        },
      });
      return;
    }
    if (type == 'hostLink.request' && payload['type'] == 'hub.providerSetup') {
      final envelope = payload['payload'] as Map;
      final operation = envelope['type'];
      if (operation == 'createOrAttach' || operation == 'terminal.restart') {
        _respond(socket, {
          'id': id,
          'ok': true,
          'payload': {
            'sessionId': (envelope['payload'] as Map)['sessionId'],
            'created': true,
            'running': true,
            'snapshotBase64': encodeTerminalHostBytes([65, 66]),
          },
        });
        return;
      }
    }
    if (type == 'setOutputPaused') {
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': true,
        'payload': <String, Object?>{
          'sessionId': 'session-1',
          'snapshotBase64': encodeTerminalHostBytes(<int>[83, 78, 65, 80]),
        },
      });
      return;
    }
    if (type == 'terminal.pulse.status' || type == 'terminal.pulse.configure') {
      final configuration = type == 'terminal.pulse.configure'
          ? payload['configuration']
          : const <String, Object?>{
              'command': 'r',
              'appendEnter': true,
              'delayMs': 2000,
            };
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': true,
        'payload': <String, Object?>{
          'configuration': configuration,
          'armed':
              type == 'terminal.pulse.configure' && payload['armed'] == true,
        },
      });
      return;
    }
    if (type == 'status.get') {
      _respond(socket, <String, Object?>{
        'id': id,
        'ok': true,
        'payload': const <String, Object?>{
          'runtimeHostVersion': '1.7.0',
          'runtimeHostCommit': 'abc1234',
          'protocolVersion': aleraTerminalHostProtocolVersion,
        },
      });
      return;
    }
    _respond(socket, <String, Object?>{
      'id': id,
      'ok': true,
      'payload': const <String, Object?>{},
    });
  }

  /// Writes a response in whichever mode this connection negotiated. The hello
  /// response itself never goes through here: it must stay a line.
  void _respond(Socket socket, Map<String, Object?> message) {
    if (!_clients.contains(socket)) {
      return;
    }
    try {
      if (_binaryFrames) {
        socket.add(encodeTerminalHostJsonFrame(jsonEncode(message)));
        return;
      }
      socket.writeln(jsonEncode(message));
    } catch (_) {
      // Timeout tests intentionally close a wedged connection while delayed
      // responses are still pending.
    }
  }

  void send(Map<String, Object?> message) {
    if (_binaryFrames) {
      _client!.add(encodeTerminalHostJsonFrame(jsonEncode(message)));
      return;
    }
    _client!.writeln(jsonEncode(message));
  }

  /// Sends PTY output the way the host would for this client's negotiated mode.
  void sendOutput(String sessionId, List<int> data) {
    if (_binaryFrames) {
      _client!.add(encodeTerminalHostOutputFrame(sessionId, data));
      return;
    }
    send(<String, Object?>{
      'event': 'output',
      'payload': <String, Object?>{
        'sessionId': sessionId,
        'dataBase64': encodeTerminalHostBytes(data),
      },
    });
  }

  void closeClient() {
    final client = _client;
    if (client == null) {
      return;
    }
    _clients.remove(client);
    client.destroy();
  }

  Future<void> dispose() async {
    await _sub?.cancel();
    final clients = _clients.toList(growable: false);
    _clients.clear();
    _client = null;
    for (final client in clients) {
      client.destroy();
    }
    await _server.close();
  }
}

int _hostTokens = 0;

/// A host makes its own token, so no two starts share one.
String _newHostToken() => 'fake-host-token-${_hostTokens += 1}';

final class _FakeTerminalHostLauncher({
  required final _TerminalHostTestServer server,
  final Future<void>? beforePublish,
  final List<String> extraRuntimeCapabilities = const [],
}) implements TerminalHostProcessLauncher {
  int starts = 0;
  final List<TerminalHostConfig> configs = <TerminalHostConfig>[];
  final List<String> controlFilePaths = <String>[];

  @override
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required TerminalHostConfig config,
  }) async {
    starts += 1;
    configs.add(config);
    controlFilePaths.add(controlFilePath);
    final token = server.token = _newHostToken();
    await beforePublish;
    await File(controlFilePath).parent.create(recursive: true);
    await File(controlFilePath).writeAsString(
      jsonEncode(<String, Object?>{
        'protocolVersion': aleraTerminalHostProtocolVersion,
        'port': server.port,
        'token': token,
        'runtimeCapabilities': <String>[
          aleraRuntimeHostCapability,
          aleraRuntimeHostBootstrapCapability,
          aleraRuntimeHostManagedWorkspaceCapability,
          aleraRuntimeHostOrchestrationCapability,
          aleraRuntimeHostTerminalRestartCapability,
          aleraRuntimeHostTerminalDeferredInputCapability,
          aleraRuntimeHostTerminalPulseCapability,
          ...extraRuntimeCapabilities,
        ],
      }),
    );
  }
}

Future<void> _writeControlFile({
  required Directory tempDir,
  String fileName = 'host.json',
  required int port,
  required String token,
  int protocolVersion = aleraTerminalHostProtocolVersion,
  bool includeRuntimeCapability = true,
  bool includeBootstrapCapability = true,
  bool includeManagedWorkspaceCapability = true,
  bool includeOrchestrationCapability = true,
  bool includeBinaryFramesCapability = false,
  bool includeRunBoardCapability = false,
  bool includeWorkflowPlansCapability = false,
  bool includeWorkspaceSectionsCapability = false,
  bool includeConfigurationSyncCapability = false,
}) async {
  final runtimeDir = Directory(p.join(tempDir.path, 'terminal_host'));
  await runtimeDir.create(recursive: true);
  final payload = <String, Object?>{
    'protocolVersion': protocolVersion,
    'port': port,
    'token': token,
  };
  final capabilities = <String>[
    if (includeRuntimeCapability) ...<String>[
      aleraRuntimeHostCapability,
      if (includeBootstrapCapability) aleraRuntimeHostBootstrapCapability,
      if (includeManagedWorkspaceCapability)
        aleraRuntimeHostManagedWorkspaceCapability,
      if (includeOrchestrationCapability)
        aleraRuntimeHostOrchestrationCapability,
      if (includeBinaryFramesCapability) aleraRuntimeHostBinaryFramesCapability,
      if (includeRunBoardCapability) aleraRuntimeHostRunsCapability,
      if (includeWorkflowPlansCapability) aleraRuntimeHostRecipesCapability,
      if (includeWorkspaceSectionsCapability)
        aleraRuntimeHostWorkspaceSectionsCapability,
      if (includeConfigurationSyncCapability)
        aleraRuntimeHostConfigurationSyncCapability,
    ],
  ];
  if (capabilities.isNotEmpty) {
    payload['runtimeCapabilities'] = capabilities;
  }
  await File(p.join(runtimeDir.path, fileName))
      .writeAsString(jsonEncode(payload));
}

final class _FailingStartupTerminalHostLauncher
    implements TerminalHostProcessLauncher {
  @override
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required TerminalHostConfig config,
  }) async {
    final controlFile = File(controlFilePath);
    await controlFile.parent.create(recursive: true);
    await controlFile.writeAsString(
      jsonEncode(<String, Object?>{
        'protocolVersion': aleraTerminalHostProtocolVersion,
        'port': 1,
        'token': _newHostToken(),
        'runtimeCapabilities': <String>[
          aleraRuntimeHostCapability,
          aleraRuntimeHostBootstrapCapability,
          aleraRuntimeHostManagedWorkspaceCapability,
          aleraRuntimeHostOrchestrationCapability,
        ],
      }),
    );
  }
}
