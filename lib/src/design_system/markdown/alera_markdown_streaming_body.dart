import 'dart:math' as math;

import 'package:alera/src/design_system/markdown/alera_markdown_selection_watch.dart';
import 'package:alera/src/design_system/markdown/alera_markdown_settled_split.dart';
import 'package:flutter/rendering.dart';
import 'package:gpt_markdown/gpt_markdown.dart';
import 'package:material_ui/material_ui.dart';

/// Markdown that is still growing, drawn as `GptMarkdown` draws it.
///
/// While [streaming], the parts that later text cannot change (see
/// [aleraMarkdownSettledCuts]) keep their parsed spans and layout, and only
/// the rest is parsed again. When the text is complete it is parsed whole, in
/// one paragraph; a selection in it would not survive that, so the parts stay
/// until it is gone.
class const AleraMarkdownStreamingBody({
  super.key,
  required final String data,
  required final bool streaming,
  required final GptMarkdownConfig config,
}) extends StatefulWidget {
  @override
  State<AleraMarkdownStreamingBody> createState() =>
      _AleraMarkdownStreamingBodyState();
}

class _AleraMarkdownStreamingBodyState
    extends State<AleraMarkdownStreamingBody> {
  final List<_SettledPart> _settled = <_SettledPart>[];
  late String _text;
  AleraMarkdownSelectionWatch? _selection;
  bool _keptForSelection = false;

  int get _settledEnd => _settled.isEmpty ? 0 : _settled.last.end;

  @override
  void initState() {
    super.initState();
    _split();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final registrar = SelectionContainer.maybeOf(context);
    if (identical(registrar, _selection?.parent)) return;
    _selection = registrar == null
        ? null
        : AleraMarkdownSelectionWatch(registrar, _handleSelection);
  }

  // Selections also change while the parts lay out, so this looks once the
  // frame is done.
  void _handleSelection() {
    if (!_keptForSelection) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_keptForSelection) return;
      if (_selection?.hasSelection ?? false) return;
      setState(() {
        _keptForSelection = false;
        _split();
      });
    });
  }

  @override
  void didUpdateWidget(covariant AleraMarkdownStreamingBody oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.streaming != widget.streaming) {
      _keptForSelection =
          !widget.streaming &&
          _settled.isNotEmpty &&
          (_selection?.hasSelection ?? false);
    }
    if (!oldWidget.config.isSame(widget.config)) {
      for (final part in _settled) {
        part.widget = null;
      }
    }
    if (oldWidget.data != widget.data ||
        oldWidget.streaming != widget.streaming) {
      _split();
    }
  }

  void _split() {
    final text = _text = aleraMarkdownNormalized(widget.data);
    final split = widget.streaming || _keptForSelection;
    if (!split || !_keepsSettledText(text)) _settled.clear();
    if (!split) return;
    for (final cut in aleraMarkdownSettledCuts(text, start: _settledEnd)) {
      final start = _settledEnd;
      _settled.add(_SettledPart(start, text.substring(start, cut)));
    }
  }

  /// Whether [text] still begins with every settled part, followed by the
  /// start of another block.
  bool _keepsSettledText(String text) =>
      text.length > _settledEnd &&
      !text.startsWith('\n', _settledEnd) &&
      _settled.every((part) => text.startsWith(part.text, part.start));

  @override
  Widget build(BuildContext context) {
    final split = _settled.isNotEmpty;
    final blankLine = split ? _blankLineHeight(context) : 0.0;
    final body = ClipRRect(
      child: Semantics(
        container: split,
        explicitChildNodes: split,
        child: _MarkdownPartStack(
          overlap: blankLine,
          children: <Widget>[
            for (final part in _settled)
              // The same instance skips the part when the view rebuilds.
              part.widget ??= _part(part.start, part.text),
            _part(
              _settledEnd,
              _text.substring(_settledEnd),
              emptyHeight: split ? blankLine : null,
            ),
          ],
        ),
      ),
    );
    final selection = _selection;
    return selection == null
        ? body
        : SelectionRegistrarScope(registrar: selection, child: body);
  }

  /// The height of one line of a block separator. A settled part ends in a
  /// separator, whose last line break opens a line more than the whole
  /// document has there.
  double _blankLineHeight(BuildContext context) {
    final painter = TextPainter(
      text: TextSpan(
        style: DefaultTextStyle.of(context).style.merge(widget.config.style),
        children: MarkdownComponent.generate(
          context,
          '\n\n',
          widget.config,
          true,
        ),
      ),
      textDirection: widget.config.textDirection,
      textScaler: MediaQuery.textScalerOf(context),
    )..layout();
    final height = painter.height / 3;
    painter.dispose();
    return height;
  }

  // Keyed by offset: the tail keeps its state when its beginning settles. The
  // parts overlap by a line, so a screen reader needs their order.
  Widget _part(int start, String text, {double? emptyHeight}) => Semantics(
    key: ValueKey<int>(start),
    container: _settled.isNotEmpty,
    sortKey: _settled.isEmpty ? null : OrdinalSortKey(start.toDouble()),
    child: RepaintBoundary(
      child: _MarkdownPart(
        text: text,
        emptyHeight: emptyHeight,
        config: widget.config,
      ),
    ),
  );
}

class _SettledPart(final int start, final String text) {
  Widget? widget;

  int get end => start + text.length;
}

/// One paragraph of the document, parsed as the root of `GptMarkdown` is.
class const _MarkdownPart({
  required final String text,

  /// The height when [text] draws nothing, as an opening `<u>` does: after a
  /// settled part that is the line its separator leaves open.
  required final double? emptyHeight,
  required final GptMarkdownConfig config,
}) extends StatefulWidget {
  @override
  State<_MarkdownPart> createState() => _MarkdownPartState();
}

class _MarkdownPartState extends State<_MarkdownPart> {
  List<InlineSpan> _spans = const <InlineSpan>[];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _parse();
  }

  @override
  void didUpdateWidget(covariant _MarkdownPart oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.text != widget.text ||
        !oldWidget.config.isSame(widget.config)) {
      _parse();
    }
  }

  void _parse() {
    _spans = MarkdownComponent.generate(
      context,
      widget.text,
      widget.config,
      true,
    );
  }

  @override
  Widget build(BuildContext context) {
    final span = TextSpan(children: _spans, style: widget.config.style);
    final emptyHeight = widget.emptyHeight;
    if (emptyHeight != null && span.toPlainText().isEmpty) {
      return SizedBox(height: emptyHeight);
    }
    return widget.config.getRich(span, isRoot: true);
  }
}

/// Stacks the parts, each one [overlap] over the end of the one before, and
/// gives each the width constraints the whole paragraph would get.
class const _MarkdownPartStack({
  required final double overlap,
  required super.children,
}) extends MultiChildRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderMarkdownPartStack(overlap);

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderMarkdownPartStack renderObject,
  ) => renderObject.overlap = overlap;
}

class _PartParentData extends ContainerBoxParentData<RenderBox> {}

class _RenderMarkdownPartStack extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _PartParentData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _PartParentData> {
  _RenderMarkdownPartStack(this._overlap);

  double _overlap;

  set overlap(double value) {
    if (_overlap == value) return;
    _overlap = value;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _PartParentData) {
      child.parentData = _PartParentData();
    }
  }

  Size _stack(
    BoxConstraints constraints,
    Size Function(RenderBox child, BoxConstraints constraints) layout, {
    bool position = false,
  }) {
    final childConstraints = constraints.widthConstraints();
    var width = 0.0;
    var height = 0.0;
    for (var child = firstChild; child != null; child = childAfter(child)) {
      final size = layout(child, childConstraints);
      if (child != firstChild) height -= _overlap;
      if (position) {
        (child.parentData! as _PartParentData).offset = Offset(0, height);
      }
      width = math.max(width, size.width);
      height += size.height;
    }
    return constraints.constrain(Size(width, height));
  }

  @override
  void performLayout() {
    size = _stack(constraints, (child, constraints) {
      child.layout(constraints, parentUsesSize: true);
      return child.size;
    }, position: true);
  }

  @override
  Size computeDryLayout(BoxConstraints constraints) => _stack(
    constraints,
    (child, constraints) => child.getDryLayout(constraints),
  );

  double _widest(double Function(RenderBox child) extent) {
    var width = 0.0;
    for (var child = firstChild; child != null; child = childAfter(child)) {
      width = math.max(width, extent(child));
    }
    return width;
  }

  double _total(double Function(RenderBox child) extent) {
    var height = 0.0;
    for (var child = firstChild; child != null; child = childAfter(child)) {
      height += extent(child) - (child == firstChild ? 0 : _overlap);
    }
    return height;
  }

  @override
  double computeMinIntrinsicWidth(double height) =>
      _widest((child) => child.getMinIntrinsicWidth(height));

  @override
  double computeMaxIntrinsicWidth(double height) =>
      _widest((child) => child.getMaxIntrinsicWidth(height));

  @override
  double computeMinIntrinsicHeight(double width) =>
      _total((child) => child.getMinIntrinsicHeight(width));

  @override
  double computeMaxIntrinsicHeight(double width) =>
      _total((child) => child.getMaxIntrinsicHeight(width));

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      defaultComputeDistanceToFirstActualBaseline(baseline);

  @override
  double? computeDryBaseline(
    covariant BoxConstraints constraints,
    TextBaseline baseline,
  ) => firstChild?.getDryBaseline(constraints.widthConstraints(), baseline);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);
}
