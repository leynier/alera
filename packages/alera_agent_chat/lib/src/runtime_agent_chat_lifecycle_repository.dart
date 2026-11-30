import 'package:alera_agent_chat/src/agent_chat_attachment_bytes.dart';
import 'package:alera_agent_chat/src/agent_chat_generated_image.dart';
import 'package:alera_agent_chat/src/agent_chat_inputs.dart';
import 'package:alera_agent_chat/src/agent_chat_json.dart';
import 'package:alera_agent_chat/src/agent_chat_lifecycle_inputs.dart';
import 'package:alera_agent_chat/src/agent_chat_lifecycle_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_mcp_sign_in.dart';
import 'package:alera_agent_chat/src/agent_chat_native_history_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_provider_skill.dart';
import 'package:alera_agent_chat/src/runtime_agent_chat_native_history_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_repository.dart';
import 'package:alera_agent_chat/src/agent_chat_timeline_projection.dart';
import 'package:alera_agent_chat/src/agent_chat_transport.dart';
import 'package:alera_agent_chat/src/agent_chat_workflow.dart';

final class RuntimeAgentChatLifecycleRepository
    extends AgentChatLifecycleRepository
    implements AgentChatNativeHistoryAccess {
  const RuntimeAgentChatLifecycleRepository(this._transport);

  final AgentChatTransport _transport;

  @override
  AgentChatNativeHistoryRepository get nativeHistory =>
      RuntimeAgentChatNativeHistoryRepository(_transport);

  @override
  Future<bool> supports(String capability) =>
      _transport.supportsCapability(capability);

  Future<AgentChatJson> _request(
    String capability,
    String verb,
    AgentChatJson payload, {
    Duration? timeout,
  }) async {
    if (!await supports(capability))
      throw AgentChatCapabilityRequired(capability);
    return _transport.request(verb, payload, timeout: timeout);
  }

  AgentChatJson _scoped(AgentChatRef chat, AgentChatJson payload) =>
      <String, Object?>{
        'chatId': chat.chatId,
        'workspaceId': chat.workspaceId,
        ...payload,
      };

  @override
  Future<AgentChatCloseResult> close(
    AgentChatRef chat, {
    required String requestId,
  }) async => AgentChatCloseResult.fromJson(
    await _request(
      AgentChatWire.capability,
      AgentChatWire.close,
      _scoped(chat, <String, Object?>{'requestId': requestId}),
    ),
  );

  @override
  Future<int> markRead(
    AgentChatRef chat, {
    required String requestId,
    required int cursor,
  }) async {
    if (cursor < 0)
      throw const FormatException('A read cursor cannot be negative.');
    final json = await _request(
      AgentChatWire.readCursorCapability,
      AgentChatWire.markRead,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'cursor': cursor,
      }),
    );
    return agentChatJsonInt(json['readCursor'] ?? json['cursor']) ?? cursor;
  }

  @override
  Future<bool> queueEdit(
    AgentChatRef chat, {
    required String requestId,
    required String queueId,
    required String text,
  }) async {
    final json = await _request(
      AgentChatWire.queueEditCapability,
      AgentChatWire.queueEdit,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'queueId': queueId,
        'text': text,
      }),
    );
    // The runtime answers `{updated: true}`; `edited` is kept for any client
    // fake that still answers with the old key.
    return agentChatJsonBool(json['updated'] ?? json['edited']);
  }

  @override
  Future<bool> queueReorder(
    AgentChatRef chat, {
    required String requestId,
    required String queueId,
    required int index,
  }) async {
    if (index < 0) {
      throw const FormatException('A queue position cannot be negative.');
    }
    final json = await _request(
      AgentChatWire.queueReorderCapability,
      AgentChatWire.queueReorder,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'queueId': queueId,
        'index': index,
      }),
    );
    return agentChatJsonBool(json['reordered']);
  }

  @override
  Future<AgentChatSendResult> queueSteer(
    AgentChatQueueSteerInput input,
  ) async => AgentChatSendResult.fromJson(
    await _request(
      AgentChatWire.queueSteerCapability,
      AgentChatWire.queueSteer,
      input.toJson(),
    ),
  );

  @override
  Future<AgentChatOpenResult> fork(
    AgentChatRef chat, {
    required String requestId,
    required String turnId,
    String? title,
  }) async => AgentChatOpenResult.fromJson(
    await _request(
      AgentChatWire.forkCapability,
      AgentChatWire.fork,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'turnId': turnId,
        'title': ?title,
      }),
    ),
  );

  @override
  Future<AgentChatRewindResult> rewind(
    AgentChatRef chat, {
    required String requestId,
    required String turnId,
  }) async => AgentChatRewindResult.fromJson(
    await _request(
      AgentChatWire.rewindCapability,
      AgentChatWire.rewind,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'turnId': turnId,
      }),
    ),
  );

  @override
  Future<bool> delete(AgentChatRef chat, {required String requestId}) async {
    final json = await _request(
      AgentChatWire.deleteCapability,
      AgentChatWire.delete,
      _scoped(chat, <String, Object?>{'requestId': requestId}),
    );
    return agentChatJsonBool(json['deleted']);
  }

  @override
  Future<AgentChatApprovalHistoryPage> approvalHistory(
    AgentChatRef chat, {
    String? before,
    int? limit,
  }) async => AgentChatApprovalHistoryPage.fromJson(
    await _request(
      AgentChatWire.approvalHistoryCapability,
      AgentChatWire.approvalHistory,
      _scoped(chat, <String, Object?>{'before': ?before, 'limit': ?limit}),
    ),
  );

  @override
  Future<AgentChatTurnDiff> turnDiff(
    AgentChatRef chat, {
    required String turnId,
  }) async => AgentChatTurnDiff.fromJson(
    await _request(
      AgentChatWire.turnDiffCapability,
      AgentChatWire.turnDiff,
      _scoped(chat, <String, Object?>{'turnId': turnId}),
    ),
  );

  @override
  Future<String> feedback(
    AgentChatRef chat, {
    required String requestId,
    String? reason,
  }) async {
    final trimmed = reason?.trim();
    final json = await _request(
      AgentChatWire.feedbackCapability,
      AgentChatWire.feedback,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        if (trimmed != null && trimmed.isNotEmpty) 'reason': trimmed,
      }),
    );
    final feedbackId = agentChatJsonString(json['feedbackId'])?.trim() ?? '';
    if (feedbackId.isEmpty) {
      throw const FormatException('The runtime returned no feedback id.');
    }
    return feedbackId;
  }

  @override
  Future<AgentChatMcpSignInStart> mcpSignIn(
    AgentChatRef chat, {
    required String requestId,
    required String server,
  }) async => AgentChatMcpSignInStart.fromJson(
    await _request(
      AgentChatWire.mcpSignInCapability,
      AgentChatWire.mcpSignIn,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'server': server,
      }),
    ),
  );

  @override
  Future<void> completeMcpSignIn(
    AgentChatRef chat, {
    required String requestId,
    required String server,
    required String callbackUrl,
  }) async {
    final json = await _request(
      AgentChatWire.mcpSignInCompleteCapability,
      AgentChatWire.mcpSignInComplete,
      _scoped(chat, <String, Object?>{
        'requestId': requestId,
        'server': server,
        'callbackUrl': callbackUrl,
      }),
      // Codex may take up to 40 seconds to report the outcome.
      timeout: const Duration(seconds: 75),
    );
    if (!agentChatJsonBool(json['signedIn'])) {
      throw const FormatException('The runtime did not finish the sign-in.');
    }
  }

  @override
  Future<AgentChatSkillList> skills(
    AgentChatRef chat, {
    bool refresh = false,
  }) async => AgentChatSkillList.fromJson(
    await _request(
      AgentChatWire.skillsCapability,
      AgentChatWire.skills,
      _scoped(chat, <String, Object?>{if (refresh) 'refresh': true}),
    ),
  );

  @override
  Future<AgentChatSubagentTranscript> subagent(
    AgentChatRef chat, {
    required String itemId,
  }) async => AgentChatSubagentTranscript.fromJson(
    await _request(
      AgentChatWire.subagentThreadsCapability,
      AgentChatWire.subagent,
      _scoped(chat, <String, Object?>{'itemId': itemId}),
    ),
  );

  @override
  Future<void> regenerateTitle(
    AgentChatRef chat, {
    required String requestId,
    bool replaceUserTitle = false,
  }) => _request(
    AgentChatWire.titleGenerationCapability,
    AgentChatWire.regenerateTitle,
    _scoped(chat, <String, Object?>{
      'requestId': requestId,
      'replaceUserTitle': replaceUserTitle,
    }),
  );

  @override
  Future<void> provideSecret(
    AgentChatRef chat, {
    required String runtimeRequestId,
    String? value,
    Map<String, String>? values,
  }) => _request(
    AgentChatWire.secretRequestsCapability,
    AgentChatWire.provideSecret,
    _scoped(chat, <String, Object?>{
      'runtimeRequestId': runtimeRequestId,
      'action': value == null && values == null ? 'decline' : 'save',
      'value': ?value,
      'values': ?values,
    }),
  );

  @override
  Future<void> forceStop(
    AgentChatRef chat, {
    required String requestId,
    String? turnId,
  }) => _request(
    AgentChatWire.forceStopCapability,
    AgentChatWire.forceStop,
    _scoped(chat, <String, Object?>{'requestId': requestId, 'turnId': ?turnId}),
  );

  @override
  Future<void> stopSubagent(
    AgentChatRef chat, {
    required String requestId,
    required String itemId,
  }) => _request(
    AgentChatWire.subagentThreadsCapability,
    AgentChatWire.stopSubagent,
    _scoped(chat, <String, Object?>{'requestId': requestId, 'itemId': itemId}),
  );

  @override
  Future<AgentChatWorkflowScript> workflowScript(
    AgentChatRef chat, {
    required String itemId,
  }) async => AgentChatWorkflowScript.fromJson(
    await _request(
      AgentChatWire.workflowsCapability,
      AgentChatWire.workflowScript,
      _scoped(chat, <String, Object?>{'itemId': itemId}),
    ),
  );

  @override
  Future<List<String>> workflowAgent(
    AgentChatRef chat, {
    required String itemId,
    required int agentIndex,
  }) async => agentChatWorkflowAgentAnswers(
    await _request(
      AgentChatWire.workflowsCapability,
      AgentChatWire.workflowAgent,
      _scoped(chat, <String, Object?>{
        'itemId': itemId,
        'agentIndex': agentIndex,
      }),
    ),
  );

  @override
  Future<AgentChatGeneratedImageChunk> generatedImage(
    AgentChatRef chat, {
    required String itemId,
    int offset = 0,
    int? length,
  }) async {
    if (offset < 0) {
      throw const FormatException('An image offset cannot be negative.');
    }
    if (length != null &&
        (length <= 0 || length > agentChatGeneratedImageChunkBytes)) {
      throw const FormatException('An image piece is 1 byte to 256 KiB.');
    }
    return AgentChatGeneratedImageChunk.fromJson(
      await _request(
        AgentChatWire.generatedImagesCapability,
        AgentChatWire.generatedImage,
        _scoped(chat, <String, Object?>{
          'itemId': itemId,
          'offset': offset,
          'length': ?length,
        }),
      ),
    );
  }

  @override
  Future<AgentChatAttachmentChunk> attachment(
    AgentChatRef chat, {
    required String attachmentId,
    int offset = 0,
    int? length,
  }) async {
    if (offset < 0) {
      throw const FormatException('An attachment offset cannot be negative.');
    }
    if (length != null &&
        (length <= 0 || length > agentChatAttachmentReadChunkBytes)) {
      throw const FormatException('An attachment piece is 1 byte to 256 KiB.');
    }
    return AgentChatAttachmentChunk.fromJson(
      await _request(
        AgentChatWire.attachmentReadCapability,
        AgentChatWire.attachmentRead,
        _scoped(chat, <String, Object?>{
          'attachmentId': attachmentId,
          'offset': offset,
          'length': ?length,
        }),
      ),
    );
  }

  @override
  Future<String> mergeBack(
    AgentChatRef chat, {
    required String requestId,
  }) async {
    final json = await _request(
      AgentChatWire.mergeBackCapability,
      AgentChatWire.mergeBack,
      _scoped(chat, <String, Object?>{'requestId': requestId}),
    );
    final target = agentChatJsonString(json['chatId']);
    if (target == null) {
      throw const FormatException('A merge-back answer names no chat.');
    }
    return target;
  }
}
