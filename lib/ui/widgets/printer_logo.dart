import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

class MinimalPrinterLogo extends StatelessWidget {
  const MinimalPrinterLogo({
    super.key,
    required this.size,
    required this.progress,
  });

  final double size;
  final double progress;

  @override
  Widget build(BuildContext context) {
    return CustomPaint(
      size: Size.square(size),
      painter: _MinimalPrinterLogoPainter(progress.clamp(0.0, 1.0)),
    );
  }
}

class _MinimalPrinterLogoPainter extends CustomPainter {
  const _MinimalPrinterLogoPainter(this.progress);

  final double progress;

  @override
  void paint(Canvas canvas, Size size) {
    final side = math.min(size.width, size.height);
    if (side <= 0) return;

    final unit = side / 96.0;
    final t = progress.clamp(0.0, 1.0);

    // Gentle spring-like pop (0..0.32 -> 0.86..1.035..1.00)
    final popT = (t / 0.32).clamp(0.0, 1.0);
    final inv = 1.0 - popT;
    final popScale = popT < 1.0
        ? 0.86 +
              0.14 * (1.0 - inv * inv * inv) +
              0.035 * math.sin(popT * math.pi)
        : 1.0;

    // Top paper glides slightly down; output sheet smoothly prints downward
    final sheetT = ((t - 0.16) / 0.56).clamp(0.0, 1.0);
    final sheetEase = 1.0 - math.pow(1.0 - sheetT, 3).toDouble();
    final topSlide = (t / 0.36).clamp(0.0, 1.0) * 3.0;

    final line1T = ((t - 0.34) / 0.24).clamp(0.0, 1.0);
    final line2T = ((t - 0.46) / 0.24).clamp(0.0, 1.0);
    final ledAlpha = (145.0 + 110.0 * math.sin(t * math.pi * 2.0).abs())
        .round()
        .clamp(0, 255);

    const inkWhite = Color(0xFFFAFAFC);
    final blackFill = Paint()..color = const Color(0xFF000000);

    Paint stroke(Color c, double w) => Paint()
      ..color = c
      ..style = PaintingStyle.stroke
      ..strokeWidth = w
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final bodyStroke = stroke(inkWhite, 3.8);
    final pageStroke = stroke(inkWhite, 3.3);
    final slotStroke = stroke(const Color(0xFF4E5666), 3.0);
    final blueStroke = stroke(const Color(0xFF3E91FF), 3.2);
    final mutedStroke = stroke(const Color(0xFF949EB0), 3.0);
    final ledPaint = Paint()..color = Color.fromARGB(ledAlpha, 62, 145, 255);

    canvas.save();
    canvas.translate(size.width * 0.5, size.height * 0.5);
    canvas.scale(unit * popScale, unit * popScale);
    canvas.translate(-48.0, -48.0);

    // Top paper tray sheet
    final topRRect = RRect.fromRectAndCorners(
      Rect.fromLTWH(30.0, 12.0 + topSlide, 36.0, 20.0),
      topLeft: const Radius.circular(5.0),
      topRight: const Radius.circular(5.0),
    );
    canvas.drawRRect(topRRect, blackFill);
    canvas.drawRRect(topRRect, pageStroke);

    // Minimal printer chassis
    final chassisRRect = RRect.fromRectAndRadius(
      const Rect.fromLTWH(14.0, 30.0, 68.0, 31.0),
      const Radius.circular(9.0),
    );
    canvas.drawRRect(chassisRRect, blackFill);
    canvas.drawRRect(chassisRRect, bodyStroke);

    // Glowing One UI Blue status LED
    canvas.drawCircle(const Offset(67.0, 40.0), 2.8, ledPaint);

    // Paper exit slot line
    canvas.drawLine(
      const Offset(25.0, 51.0),
      const Offset(71.0, 51.0),
      slotStroke,
    );

    // Emerging printed page
    final pageH = 6.0 + 22.0 * sheetEase;
    final outRRect = RRect.fromRectAndCorners(
      Rect.fromLTWH(29.0, 51.0, 38.0, pageH),
      bottomLeft: const Radius.circular(5.5),
      bottomRight: const Radius.circular(5.5),
    );
    canvas.drawRRect(outRRect, blackFill);
    canvas.drawRRect(outRRect, pageStroke);

    // Minimal animated ink strokes drawing across emerging sheet
    if (line1T > 0.02 && pageH > 13.0) {
      canvas.drawLine(
        const Offset(37.0, 60.0),
        Offset(37.0 + 22.0 * line1T, 60.0),
        blueStroke,
      );
    }
    if (line2T > 0.02 && pageH > 20.0) {
      canvas.drawLine(
        const Offset(37.0, 68.0),
        Offset(37.0 + 16.0 * line2T, 68.0),
        mutedStroke,
      );
    }

    canvas.restore();
  }

  @override
  bool shouldRepaint(_MinimalPrinterLogoPainter old) =>
      (old.progress - progress).abs() > 0.002;
}
