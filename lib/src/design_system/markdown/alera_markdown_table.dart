import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_table_text.dart';
import 'package:alera/src/design_system/menus/alera_menu_item.dart';
import 'package:alera/src/design_system/surfaces/alera_popover.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:gpt_markdown/gpt_markdown.dart';

/// [rows] as the table data the copy formats read.
AleraMarkdownTableData aleraMarkdownTableData(List<CustomTableRow> rows) {
  final columns = rows.isEmpty ? 0 : rows.first.fields.length;
  return AleraMarkdownTableData(
    rows: <List<String>>[
      for (final row in rows)
        <String>[for (final field in row.fields) field.data],
    ],
    alignments: <TextAlign>[
      for (var column = 0; column < columns; column += 1)
        rows.first.fields[column].alignment,
    ],
    hasHeader: rows.isNotEmpty && rows.first.isHeader,
  );
}

/// A Markdown table drawn with Alera's tokens. Its cells keep the inline
/// Markdown of the view around it, and a menu revealed on hover copies the
/// table as Markdown, TSV, CSV or aligned text.
class const AleraMarkdownTable({
  super.key,
  required final List<CustomTableRow> rows,
  required final GptMarkdownConfig config,
}) extends StatefulWidget {
  @override
  State<AleraMarkdownTable> createState() => _AleraMarkdownTableState();
}

class _AleraMarkdownTableState extends State<AleraMarkdownTable> {
  final ValueNotifier<bool> _hovered = ValueNotifier<bool>(false);
  final AleraPopoverController _menu = AleraPopoverController();
  final ScrollController _scroll = ScrollController();

  @override
  void dispose() {
    _hovered.dispose();
    _menu.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _copy(AleraTableCopyFormat format) async {
    final text = aleraMarkdownTableText(
      aleraMarkdownTableData(widget.rows),
      format,
    );
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } on PlatformException {
      AleraToast.publish(message: 'Could not copy the table.', tone: .error);
      return;
    }
    AleraToast.publish(message: 'Table copied.');
  }

  @override
  Widget build(BuildContext context) {
    final rows = widget.rows;
    if (rows.isEmpty) return const SizedBox.shrink();
    final cellConfig = widget.config.copyWith(scope: MarkdownScope.tableCell);
    final table = Table(
      textDirection: widget.config.textDirection,
      defaultColumnWidth: CustomTableColumnWidth(),
      defaultVerticalAlignment: TableCellVerticalAlignment.middle,
      border: TableBorder.all(
        color: AleraTokens.borderSubtle,
        borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
      ),
      children: <TableRow>[
        for (final row in rows)
          TableRow(
            decoration: row.isHeader
                ? const BoxDecoration(color: AleraTokens.surface)
                : null,
            children: <Widget>[
              for (final field in row.fields)
                Align(
                  alignment: switch (field.alignment) {
                    TextAlign.center => Alignment.center,
                    TextAlign.right => Alignment.centerRight,
                    _ => Alignment.centerLeft,
                  },
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: AleraTokens.space8,
                      vertical: AleraTokens.space4,
                    ),
                    child: field.data.trim().isEmpty
                        ? const SizedBox.shrink()
                        : MdWidget(
                            context,
                            field.data.trim(),
                            false,
                            config: row.isHeader
                                ? cellConfig.copyWith(
                                    style:
                                        (cellConfig.style ?? const TextStyle())
                                            .copyWith(
                                              fontWeight: FontWeight.w600,
                                            ),
                                  )
                                : cellConfig,
                          ),
                  ),
                ),
            ],
          ),
      ],
    );
    return MouseRegion(
      onEnter: (_) => _hovered.value = true,
      onExit: (_) => _hovered.value = false,
      child: Stack(
        children: <Widget>[
          Scrollbar(
            controller: _scroll,
            child: SingleChildScrollView(
              controller: _scroll,
              scrollDirection: Axis.horizontal,
              child: table,
            ),
          ),
          Positioned(
            top: AleraTokens.space2,
            right: AleraTokens.space2,
            child: SelectionContainer.disabled(child: _copyMenu()),
          ),
        ],
      ),
    );
  }

  Widget _copyMenu() => ValueListenableBuilder<bool>(
    valueListenable: _hovered,
    builder: (context, hovered, child) => ListenableBuilder(
      listenable: _menu,
      builder: (context, _) => AnimatedOpacity(
        opacity: hovered || _menu.isOpen ? 1 : 0,
        duration: AleraTokens.durationFast,
        alwaysIncludeSemantics: true,
        child: child,
      ),
    ),
    child: AleraPopover(
      controller: _menu,
      toggleOnAnchorTap: false,
      width: AleraTokens.contextMenuWidth,
      builder: (context, close) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          for (final format in AleraTableCopyFormat.values)
            AleraMenuItem(
              key: ValueKey<String>('alera-table-copy-${format.name}'),
              label: format.label,
              selected: false,
              onTap: () {
                close();
                unawaited(_copy(format));
              },
            ),
        ],
      ),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: AleraTokens.bg,
          borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
        ),
        child: AleraIconButton(
          key: const ValueKey<String>('alera-table-copy'),
          tooltip: 'Copy Table',
          icon: AleraIcons.copy,
          iconSize: AleraTokens.iconSm,
          minSize: AleraTokens.iconButtonSm,
          onPressed: _menu.toggle,
        ),
      ),
    ),
  );
}
