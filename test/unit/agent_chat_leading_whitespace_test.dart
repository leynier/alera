import 'package:alera/src/features/agent_chat/presentation/agent_chat_markdown.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('typed indentation survives as non-breaking spaces', () {
    expect(
      agentChatKeepLeadingWhitespace('Plan\n   Step one\n\tDetail'),
      'Plan\n   Step one\n    Detail',
    );
  });

  test('lists, quotes and code keep the indentation Markdown reads', () {
    const text = '- item\n  - nested\n> quote\n```\n    code\n```';
    expect(agentChatKeepLeadingWhitespace(text), text);
  });
}
