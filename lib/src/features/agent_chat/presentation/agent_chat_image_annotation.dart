import 'dart:ui' as ui;

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_chat/presentation/agent_chat_image_annotation_painter.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Stores the drawn PNG as [fileName]; false when it could not be stored.
typedef AgentChatAnnotationSave = Future<bool> Function(
  Uint8List png,
  String fileName,
);

const List<(Color, String)> _colors = <(Color, String)>[
  (Color(0xFFEF4444), 'Red'),
  (AleraTokens.warning, 'Orange'),
  (AleraTokens.success, 'Green'),
  (AleraTokens.info, 'Blue'),
  (Color(0xFFFFFFFF), 'White'),
  (Color(0xFF000000), 'Black'),
];

/// Pen widths in screen pixels at the size the image is shown.
const List<(double, String)> _widths = <(double, String)>[
  (2, 'Thin'),
  (4, 'Medium'),
  (8, 'Thick'),
];

/// Draws over [image] in place. Save hands the flattened PNG to [onSave];
/// Cancel, Escape, or saving an untouched image leaves through [onCancel]
/// and keeps the original.
class const AgentChatImageAnnotationEditor({
  super.key,
  required final ui.Image image,
  required final String name,
  required final AgentChatAnnotationSave onSave,
  required final VoidCallback onCancel,
  final VoidCallback? onSaved,
}) extends StatefulWidget {
  @override
  State<AgentChatImageAnnotationEditor> createState() =>
      _AgentChatImageAnnotationEditorState();
}

class _AgentChatImageAnnotationEditorState
    extends State<AgentChatImageAnnotationEditor> {
  final FocusNode _focus = FocusNode(debugLabel: 'AgentChatImageAnnotation');
  List<AgentChatAnnotationStroke> _strokes = <AgentChatAnnotationStroke>[];
  AgentChatAnnotationStroke? _active;
  // Every edit pushes the strokes it replaced, so Clear can be undone too.
  final List<List<AgentChatAnnotationStroke>> _history =
      <List<AgentChatAnnotationStroke>>[];
  int _revision = 0;
  Color _color = _colors.first.$1;
  double _width = _widths[1].$1;
  bool _saving = false;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    _focus.requestFocus();
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  void _commit(List<AgentChatAnnotationStroke> next) => setState(() {
    _history.add(_strokes);
    _strokes = next;
  });

  void _undo() {
    if (_history.isEmpty || _saving || _active != null) return;
    setState(() => _strokes = _history.removeLast());
  }

  void _clear() {
    if (_strokes.isEmpty || _saving) return;
    _commit(<AgentChatAnnotationStroke>[]);
  }

  Future<void> _save() async {
    if (_saving || _active != null) return;
    if (_strokes.isEmpty) {
      widget.onCancel();
      return;
    }
    setState(() {
      _saving = true;
      _failed = false;
    });
    var saved = false;
    try {
      final png = await renderAgentChatAnnotatedPng(widget.image, _strokes);
      saved =
          png != null &&
          await widget.onSave(png, agentChatAnnotatedImageName(widget.name));
    } on Object {
      saved = false;
    }
    if (!mounted) return;
    if (saved) {
      widget.onSaved?.call();
      return;
    }
    setState(() {
      _saving = false;
      _failed = true;
    });
  }

  void _cancel() {
    if (!_saving) widget.onCancel();
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    final key = event.logicalKey;
    final keys = HardwareKeyboard.instance;
    if (key == LogicalKeyboardKey.keyZ &&
        (keys.isControlPressed || keys.isMetaPressed) &&
        !keys.isShiftPressed) {
      _undo();
      return .handled;
    }
    if (key == LogicalKeyboardKey.escape) {
      _cancel();
      return .handled;
    }
    // Enter on a focused toolbar button presses that button instead.
    if ((key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter) &&
        node.hasPrimaryFocus) {
      _save();
      return .handled;
    }
    return .ignored;
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _focus,
    onKeyEvent: _onKey,
    child: Column(
      key: const ValueKey<String>('agent-chat-image-annotation'),
      children: <Widget>[
        _toolbar(context),
        const SizedBox(height: AleraTokens.space12),
        Expanded(child: Center(child: _surface())),
      ],
    ),
  );

  Widget _surface() => AspectRatio(
    aspectRatio: widget.image.width / widget.image.height,
    child: LayoutBuilder(
      builder: (context, constraints) {
        final scale = widget.image.width / constraints.maxWidth;
        Offset toImage(Offset local) => local * scale;
        return MouseRegion(
          cursor: SystemMouseCursors.precise,
          child: GestureDetector(
            key: const ValueKey<String>('agent-chat-image-annotation-surface'),
            dragStartBehavior: .down,
            onPanStart: _saving
                ? null
                : (details) {
                    // Drawing returns focus here so Enter saves afterwards.
                    _focus.requestFocus();
                    setState(
                      () => _active = AgentChatAnnotationStroke(
                        color: _color,
                        width: _width * scale,
                        start: toImage(details.localPosition),
                      ),
                    );
                  },
            onPanUpdate: (details) {
              final active = _active;
              if (active == null) return;
              active.points.add(toImage(details.localPosition));
              setState(() => _revision += 1);
            },
            onPanEnd: (_) => _finishStroke(),
            onPanCancel: _finishStroke,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
              child: CustomPaint(
                size: Size.infinite,
                painter: AgentChatAnnotationPainter(
                  image: widget.image,
                  strokes: <AgentChatAnnotationStroke>[..._strokes, ?_active],
                  revision: _revision,
                ),
              ),
            ),
          ),
        );
      },
    ),
  );

  void _finishStroke() {
    final active = _active;
    if (active == null) return;
    _active = null;
    _commit(<AgentChatAnnotationStroke>[..._strokes, active]);
  }

  Widget _toolbar(BuildContext context) => Material(
    color: AleraTokens.surfaceElevated,
    borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.space4),
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          Wrap(
            alignment: .center,
            crossAxisAlignment: .center,
            spacing: AleraTokens.space4,
            runSpacing: AleraTokens.space4,
            children: <Widget>[
              for (final (color, label) in _colors)
                _Choice(
                  key: ValueKey<String>('agent-chat-annotation-color-$label'),
                  label: '$label Pen',
                  selected: _color == color,
                  onPressed: _saving ? null : () => _pick(color: color),
                  child: _Dot(color: color, size: AleraTokens.space12),
                ),
              const SizedBox(width: AleraTokens.space8),
              for (final (width, label) in _widths)
                _Choice(
                  key: ValueKey<String>('agent-chat-annotation-width-$label'),
                  label: '$label Stroke',
                  selected: _width == width,
                  onPressed: _saving ? null : () => _pick(width: width),
                  child: _Dot(
                    color: AleraTokens.foreground,
                    size: width + AleraTokens.space2,
                  ),
                ),
              const SizedBox(width: AleraTokens.space8),
              AleraIconButton(
                key: const ValueKey<String>('agent-chat-annotation-undo'),
                tooltip: 'Undo',
                icon: AleraIcons.undo,
                onPressed: _history.isEmpty || _saving ? null : _undo,
              ),
              AleraIconButton(
                key: const ValueKey<String>('agent-chat-annotation-clear'),
                tooltip: 'Clear Drawing',
                icon: AleraIcons.clearDrawing,
                onPressed: _strokes.isEmpty || _saving ? null : _clear,
              ),
              const SizedBox(width: AleraTokens.space8),
              TextButton(
                key: const ValueKey<String>('agent-chat-annotation-cancel'),
                onPressed: _saving ? null : _cancel,
                child: const Text('Cancel'),
              ),
              FilledButton(
                key: const ValueKey<String>('agent-chat-annotation-save'),
                onPressed: _saving ? null : _save,
                child: const Text('Save'),
              ),
            ],
          ),
          if (_failed)
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space4),
              child: Text(
                'The drawing could not be saved. Try again or cancel.',
                style: Theme.of(context).textTheme.labelMedium
                    ?.copyWith(color: AleraTokens.error),
              ),
            ),
        ],
      ),
    ),
  );

  void _pick({Color? color, double? width}) {
    setState(() {
      _color = color ?? _color;
      _width = width ?? _width;
    });
    _focus.requestFocus();
  }
}

class const _Choice({
  super.key,
  required final String label,
  required final bool selected,
  required final VoidCallback? onPressed,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: label,
    child: Semantics(
      button: true,
      selected: selected,
      label: label,
      excludeSemantics: true,
      child: InkWell(
        onTap: onPressed,
        canRequestFocus: false,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        child: Ink(
          width: AleraTokens.space24 + AleraTokens.space4,
          height: AleraTokens.space24 + AleraTokens.space4,
          decoration: BoxDecoration(
            color: selected ? AleraTokens.accentSubtle : null,
            borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
            border: selected ? Border.all(color: AleraTokens.border) : null,
          ),
          child: Center(child: child),
        ),
      ),
    ),
  );
}

class const _Dot({required final Color color, required final double size})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: size,
    height: size,
    decoration: BoxDecoration(
      color: color,
      shape: BoxShape.circle,
      border: Border.all(color: AleraTokens.foregroundFaint),
    ),
  );
}
