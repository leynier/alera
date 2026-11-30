import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';
import 'package:path/path.dart' as p;

/// One pen stroke in the image's own pixels, so the drawing keeps its place
/// whatever size the preview shows the image at.
final class AgentChatAnnotationStroke {
  AgentChatAnnotationStroke({
    required this.color,
    required this.width,
    required Offset start,
  }) : points = <Offset>[start];

  final Color color;
  final double width;
  final List<Offset> points;
}

/// Paints [image] scaled to the canvas with [strokes] over it.
final class AgentChatAnnotationPainter extends CustomPainter {
  AgentChatAnnotationPainter({
    required this.image,
    required this.strokes,
    required this.revision,
  });

  final ui.Image image;
  final List<AgentChatAnnotationStroke> strokes;

  /// Bumps on every point so a stroke in progress repaints.
  final int revision;

  @override
  void paint(Canvas canvas, Size size) {
    canvas
      ..save()
      ..scale(size.width / image.width, size.height / image.height)
      ..drawImage(image, Offset.zero, Paint()..filterQuality = .medium);
    for (final stroke in strokes) {
      _paintStroke(canvas, stroke);
    }
    canvas.restore();
  }

  static void _paintStroke(Canvas canvas, AgentChatAnnotationStroke stroke) {
    final paint = Paint()
      ..color = stroke.color
      ..strokeWidth = stroke.width
      ..strokeCap = .round
      ..strokeJoin = .round
      ..style = .stroke;
    final points = stroke.points;
    if (points.length == 1) {
      canvas.drawCircle(points.single, stroke.width / 2, paint..style = .fill);
      return;
    }
    // Curves through the midpoints keep fast strokes smooth.
    final path = Path()..moveTo(points.first.dx, points.first.dy);
    for (var index = 1; index < points.length - 1; index += 1) {
      final mid = Offset.lerp(points[index], points[index + 1], 0.5)!;
      path.quadraticBezierTo(
        points[index].dx,
        points[index].dy,
        mid.dx,
        mid.dy,
      );
    }
    path.lineTo(points.last.dx, points.last.dy);
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(AgentChatAnnotationPainter oldDelegate) =>
      oldDelegate.image != image ||
      oldDelegate.strokes != strokes ||
      oldDelegate.revision != revision;
}

/// The PNG bytes of [image] at its own resolution with [strokes] drawn on
/// it, or null when the engine cannot encode it.
Future<Uint8List?> renderAgentChatAnnotatedPng(
  ui.Image image,
  List<AgentChatAnnotationStroke> strokes,
) async {
  final recorder = ui.PictureRecorder();
  AgentChatAnnotationPainter(image: image, strokes: strokes, revision: 0).paint(
    Canvas(recorder),
    Size(image.width.toDouble(), image.height.toDouble()),
  );
  final picture = recorder.endRecording();
  final flattened = await picture.toImage(image.width, image.height);
  picture.dispose();
  try {
    final data = await flattened.toByteData(format: .png);
    return data?.buffer.asUint8List();
  } finally {
    flattened.dispose();
  }
}

/// The drawn copy of [name] is always a PNG.
String agentChatAnnotatedImageName(String name) {
  final stem = p.basenameWithoutExtension(name).trim();
  return '${stem.isEmpty ? 'Drawing' : stem}.png';
}
