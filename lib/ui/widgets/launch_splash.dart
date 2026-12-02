import 'package:material_ui/material_ui.dart';

import 'oneui_components.dart';
import 'printer_logo.dart';

/// Full-screen launch splash.
///
/// Reads [animation].value each frame — the owning state drives it via
/// addListener + setState, so this widget has no controller of its own.
class LaunchSplash extends StatelessWidget {
  const LaunchSplash({
    super.key,
    required this.animation,
    required this.onDismiss,
  });

  /// Externally driven 0.0 → 1.0 controller.
  final Animation<double> animation;

  /// Called when the user taps to skip the splash.
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final v = animation.value;
    final drawProgress = (v / 0.78).clamp(0.0, 1.0);
    final opacity = v <= 0.78
        ? 1.0
        : (1.0 - ((v - 0.78) / 0.22)).clamp(0.0, 1.0);
    return GestureDetector(
      onTap: onDismiss,
      child: Opacity(
        opacity: opacity,
        child: Container(
          color: OneUiColors.bgBlack,
          child: Center(
            child: MinimalPrinterLogo(size: 92, progress: drawProgress),
          ),
        ),
      ),
    );
  }
}
