import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

enum AppIconId {
  printer,
  zoomIn,
  folder,
  usb,
  refresh,
  close,
  chevronLeft,
  chevronRight,
  minus,
  plus,
  fullscreen,
}

/// Custom One UI rounded vector icon mirroring `assets/icons/*.svg` (`18×18`, `1.75` stroke).
class AppIcon extends StatelessWidget {
  const AppIcon(
    this.id, {
    super.key,
    this.size = 16,
    this.color = Colors.white,
  });

  final AppIconId id;
  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: size,
      height: size,
      child: CustomPaint(
        painter: _AppIconPainter(id: id, color: color),
      ),
    );
  }
}

class _AppIconPainter extends CustomPainter {
  const _AppIconPainter({required this.id, required this.color});

  final AppIconId id;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final s = size.width / 18.0;
    canvas.save();
    canvas.scale(s, s);

    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.75
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final fill = Paint()
      ..color = color
      ..style = PaintingStyle.fill;

    switch (id) {
      case AppIconId.printer:
        final top = Path()
          ..moveTo(5.25, 6)
          ..lineTo(5.25, 3.25)
          ..quadraticBezierTo(5.25, 2.25, 6.25, 2.25)
          ..lineTo(11.75, 2.25)
          ..quadraticBezierTo(12.75, 2.25, 12.75, 3.25)
          ..lineTo(12.75, 6);
        canvas.drawPath(top, stroke);

        final body = Path()
          ..moveTo(5.25, 12.5)
          ..lineTo(3.75, 12.5)
          ..arcToPoint(
            const Offset(2.25, 11),
            radius: const Radius.circular(1.5),
          )
          ..lineTo(2.25, 7.75)
          ..arcToPoint(const Offset(4, 6), radius: const Radius.circular(1.75))
          ..lineTo(14, 6)
          ..arcToPoint(
            const Offset(15.75, 7.75),
            radius: const Radius.circular(1.75),
          )
          ..lineTo(15.75, 11)
          ..arcToPoint(
            const Offset(14.25, 12.5),
            radius: const Radius.circular(1.5),
          )
          ..lineTo(12.75, 12.5);
        canvas.drawPath(body, stroke);

        canvas.drawRRect(
          RRect.fromRectAndRadius(
            const Rect.fromLTWH(5.25, 10.5, 7.5, 5),
            const Radius.circular(1),
          ),
          stroke,
        );
        canvas.drawCircle(const Offset(12.75, 8.25), 0.75, fill);

      case AppIconId.zoomIn:
        canvas.drawCircle(const Offset(8, 8), 5.25, stroke);
        canvas.drawLine(
          const Offset(11.85, 11.85),
          const Offset(15.5, 15.5),
          stroke,
        );
        canvas.drawLine(const Offset(8, 5.75), const Offset(8, 10.25), stroke);
        canvas.drawLine(const Offset(5.75, 8), const Offset(10.25, 8), stroke);

      case AppIconId.folder:
        final p = Path()
          ..moveTo(2.25, 5)
          ..arcToPoint(
            const Offset(4, 3.25),
            radius: const Radius.circular(1.75),
          )
          ..lineTo(7, 3.25)
          ..lineTo(8.5, 5)
          ..lineTo(14, 5)
          ..arcToPoint(
            const Offset(15.75, 6.75),
            radius: const Radius.circular(1.75),
          )
          ..lineTo(15.75, 13.25)
          ..arcToPoint(
            const Offset(14, 15),
            radius: const Radius.circular(1.75),
          )
          ..lineTo(4, 15)
          ..arcToPoint(
            const Offset(2.25, 13.25),
            radius: const Radius.circular(1.75),
          )
          ..close();
        canvas.drawPath(p, stroke);

      case AppIconId.usb:
        // Standard Lucide diagonal USB icon (24x24 scaled to 18x18 canvas).
        canvas.save();
        canvas.scale(0.75, 0.75);
        final usbStroke = Paint()
          ..color = color
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2.0
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round;
        canvas.drawCircle(const Offset(10, 7), 1, usbStroke);
        canvas.drawCircle(const Offset(4, 20), 1, usbStroke);
        canvas.drawLine(
          const Offset(4.7, 19.3),
          const Offset(19, 5),
          usbStroke,
        );
        final arrow = Path()
          ..moveTo(21, 3)
          ..lineTo(18, 4)
          ..lineTo(20, 6)
          ..close();
        canvas.drawPath(arrow, usbStroke);
        final branchLeft = Path()
          ..moveTo(9.26, 7.68)
          ..lineTo(5, 12)
          ..lineTo(7, 17);
        canvas.drawPath(branchLeft, usbStroke);
        final branchRight = Path()
          ..moveTo(10, 14)
          ..lineTo(15, 16)
          ..lineTo(18.5, 12.5);
        canvas.drawPath(branchRight, usbStroke);
        final diamond = Path()
          ..moveTo(18, 12)
          ..lineTo(19, 11)
          ..lineTo(20, 12)
          ..lineTo(19, 13)
          ..close();
        canvas.drawPath(diamond, usbStroke);
        canvas.restore();

      case AppIconId.refresh:
        canvas.drawArc(
          Rect.fromCircle(center: const Offset(9, 9), radius: 5.75),
          -math.pi * 0.25,
          math.pi * 1.68,
          false,
          stroke,
        );
        final arrow = Path()
          ..moveTo(14.75, 2.75)
          ..lineTo(14.75, 5.75)
          ..lineTo(11.75, 5.75);
        canvas.drawPath(arrow, stroke);

      case AppIconId.close:
        canvas.drawLine(
          const Offset(4.25, 4.25),
          const Offset(13.75, 13.75),
          stroke,
        );
        canvas.drawLine(
          const Offset(13.75, 4.25),
          const Offset(4.25, 13.75),
          stroke,
        );

      case AppIconId.chevronLeft:
        final p = Path()
          ..moveTo(11, 4)
          ..lineTo(6, 9)
          ..lineTo(11, 14);
        canvas.drawPath(p, stroke);

      case AppIconId.chevronRight:
        final p = Path()
          ..moveTo(7, 4)
          ..lineTo(12, 9)
          ..lineTo(7, 14);
        canvas.drawPath(p, stroke);

      case AppIconId.minus:
        canvas.drawLine(const Offset(4.25, 9), const Offset(13.75, 9), stroke);

      case AppIconId.plus:
        canvas.drawLine(const Offset(9, 4.25), const Offset(9, 13.75), stroke);
        canvas.drawLine(const Offset(4.25, 9), const Offset(13.75, 9), stroke);

      case AppIconId.fullscreen:
        final tl = Path()
          ..moveTo(3, 6.5)
          ..lineTo(3, 3.75)
          ..arcToPoint(
            const Offset(3.75, 3),
            radius: const Radius.circular(0.75),
          )
          ..lineTo(6.5, 3);
        final tr = Path()
          ..moveTo(11.5, 3)
          ..lineTo(14.25, 3)
          ..arcToPoint(
            const Offset(15, 3.75),
            radius: const Radius.circular(0.75),
          )
          ..lineTo(15, 6.5);
        final br = Path()
          ..moveTo(15, 11.5)
          ..lineTo(15, 14.25)
          ..arcToPoint(
            const Offset(14.25, 15),
            radius: const Radius.circular(0.75),
          )
          ..lineTo(11.5, 15);
        final bl = Path()
          ..moveTo(6.5, 15)
          ..lineTo(3.75, 15)
          ..arcToPoint(
            const Offset(3, 14.25),
            radius: const Radius.circular(0.75),
          )
          ..lineTo(3, 11.5);
        canvas.drawPath(tl, stroke);
        canvas.drawPath(tr, stroke);
        canvas.drawPath(br, stroke);
        canvas.drawPath(bl, stroke);
    }

    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _AppIconPainter oldDelegate) =>
      oldDelegate.id != id || oldDelegate.color != color;
}
