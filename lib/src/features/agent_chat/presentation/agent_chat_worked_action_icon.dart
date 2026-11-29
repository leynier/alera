import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera_agent_chat/alera_agent_chat.dart';
import 'package:flutter/widgets.dart';

/// The icon a worked action row leads with.
IconData agentChatWorkedActionIcon(AgentChatWorkedActionKind kind) =>
    switch (kind) {
      AgentChatWorkedActionKind.review => AleraIcons.review,
      AgentChatWorkedActionKind.edit => AleraIcons.edit,
      AgentChatWorkedActionKind.read => AleraIcons.read,
      AgentChatWorkedActionKind.viewImage => AleraIcons.viewImage,
      AgentChatWorkedActionKind.generateImage => AleraIcons.viewImage,
      AgentChatWorkedActionKind.listFiles => AleraIcons.file,
      AgentChatWorkedActionKind.search => AleraIcons.search,
      AgentChatWorkedActionKind.webSearch => AleraIcons.public,
      AgentChatWorkedActionKind.delegate => AleraIcons.agent,
      AgentChatWorkedActionKind.tool => AleraIcons.devTools,
      AgentChatWorkedActionKind.ran => AleraIcons.terminal,
    };
