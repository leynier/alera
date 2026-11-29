import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_svg/flutter_svg.dart';

class const AgentQuotaProviderIcon({
  super.key,
  required final AgentQuotaProviderId provider,
  final double size = 14,
  final bool showTooltip = true,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final agentType = switch (provider) {
      AgentQuotaProviderId.claude => AgentType.claude,
      AgentQuotaProviderId.codex => AgentType.codex,
      AgentQuotaProviderId.grok => AgentType.grok,
      AgentQuotaProviderId.cursor => AgentType.cursor,
      AgentQuotaProviderId.antigravity => AgentType.agy,
      AgentQuotaProviderId.opencode => AgentType.opencode,
      _ => null,
    };
    if (agentType != null) {
      return AgentIdentityIcon(
        agentType: agentType,
        size: size,
        color: AleraTokens.foregroundMuted,
        showTooltip: showTooltip,
      );
    }
    final asset = switch (provider) {
      AgentQuotaProviderId.kimi => 'assets/agents/kimi.svg',
      AgentQuotaProviderId.minimax => 'assets/agents/minimax.svg',
      AgentQuotaProviderId.zai => 'assets/agents/zai.svg',
      AgentQuotaProviderId.muse => null,
      _ => throw StateError('Provider icon is not configured: $provider'),
    };
    final icon = Semantics(
      label: provider.label,
      child: asset == null
          ? Icon(
              Icons.smart_toy_outlined,
              size: size,
              color: AleraTokens.foregroundMuted,
            )
          : SvgPicture.asset(asset, width: size, height: size),
    );
    return showTooltip ? Tooltip(message: provider.label, child: icon) : icon;
  }
}
