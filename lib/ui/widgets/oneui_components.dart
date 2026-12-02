import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'app_icons.dart';

class OneUiColors {
  OneUiColors._();
  static const bgBlack = Color(0xFF000000);
  static const cardSurface = Color(0xFF17171A);
  static const cardBorder = Color(0xFF26262C);
  static const chipSurface = Color(0xFF232328);
  static const blue = Color(0xFF3E91FF);
  static const blueTint = Color(0xFF142846);
  static const green = Color(0xFF2FD170);
  static const amber = Color(0xFFFFB300);
  static const red = Color(0xFFFF5252);
  static const textPrimary = Color(0xFFFAFAFC);
  static const textSecondary = Color(0xFF9898A0);
  static const textMuted = Color(0xFF6E6E78);
}

class OneUiCard extends StatelessWidget {
  const OneUiCard({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        gradient: const LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [Color(0xFF1C1E24), Color(0xFF141519)],
        ),
        borderRadius: BorderRadius.circular(26),
        border: Border.all(color: const Color(0xFF2C2E37), width: 1),
        boxShadow: [
          BoxShadow(
            color: Colors.black.withValues(alpha: 0.32),
            blurRadius: 16,
            offset: const Offset(0, 6),
          ),
        ],
      ),
      child: child,
    );
  }
}

class SectionLabel extends StatelessWidget {
  const SectionLabel(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) {
    return Text(
      text,
      style: const TextStyle(
        fontSize: 12.5,
        fontWeight: FontWeight.w600,
        color: OneUiColors.textSecondary,
      ),
    );
  }
}

class OneUiChip extends StatelessWidget {
  const OneUiChip({
    super.key,
    required this.label,
    required this.active,
    required this.onTap,
    this.icon,
  });

  final String label;
  final bool active;
  final VoidCallback? onTap;
  final AppIconId? icon;

  @override
  Widget build(BuildContext context) {
    final fg = active ? OneUiColors.blue : OneUiColors.textPrimary;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap == null
          ? null
          : () {
              HapticFeedback.selectionClick();
              onTap!();
            },
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 160),
        curve: Curves.easeOutCubic,
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        decoration: BoxDecoration(
          gradient: active
              ? const LinearGradient(
                  begin: Alignment.topLeft,
                  end: Alignment.bottomRight,
                  colors: [Color(0xFF1B365E), Color(0xFF132643)],
                )
              : const LinearGradient(
                  begin: Alignment.topLeft,
                  end: Alignment.bottomRight,
                  colors: [Color(0xFF20222A), Color(0xFF1B1D24)],
                ),
          borderRadius: BorderRadius.circular(14),
          border: Border.all(
            color: active ? OneUiColors.blue : const Color(0xFF2D2F39),
            width: 1.2,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (icon != null) ...[
              AppIcon(icon!, size: 15, color: fg),
              const SizedBox(width: 6),
            ],
            AnimatedDefaultTextStyle(
              duration: const Duration(milliseconds: 160),
              curve: Curves.easeOutCubic,
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: active ? FontWeight.w600 : FontWeight.w500,
                color: fg,
              ),
              child: Text(label),
            ),
          ],
        ),
      ),
    );
  }
}

class OneUiSolidButton extends StatelessWidget {
  const OneUiSolidButton({
    super.key,
    required this.label,
    required this.background,
    required this.foreground,
    required this.onTap,
    this.icon,
    this.elevated = false,
    this.horizontalPadding = 14,
    this.verticalPadding = 9,
    this.radius = 16,
  });

  final String label;
  final Color background;
  final Color foreground;
  final VoidCallback? onTap;
  final AppIconId? icon;
  final bool elevated;
  final double horizontalPadding;
  final double verticalPadding;
  final double radius;

  @override
  Widget build(BuildContext context) {
    final isPrimaryBlue = background == OneUiColors.blue;
    return AnimatedContainer(
      duration: const Duration(milliseconds: 180),
      curve: Curves.easeOutCubic,
      decoration: BoxDecoration(
        gradient: isPrimaryBlue
            ? const LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: [Color(0xFF4FA3FF), Color(0xFF2878FF)],
              )
            : LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: [background, background],
              ),
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(
          color: Colors.white.withValues(alpha: isPrimaryBlue ? 0.20 : 0.08),
          width: 1,
        ),
        boxShadow: elevated
            ? [
                BoxShadow(
                  color: background.withValues(alpha: 0.34),
                  blurRadius: 12,
                  offset: const Offset(0, 4),
                ),
              ]
            : null,
      ),
      child: Material(
        color: Colors.transparent,
        borderRadius: BorderRadius.circular(radius),
        child: InkWell(
          onTap: onTap == null
              ? null
              : () {
                  HapticFeedback.lightImpact();
                  onTap!();
                },
          borderRadius: BorderRadius.circular(radius),
          child: Padding(
            padding: EdgeInsets.symmetric(
              horizontal: horizontalPadding,
              vertical: verticalPadding,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (icon != null) ...[
                  AppIcon(icon!, size: 16, color: foreground),
                  const SizedBox(width: 6),
                ],
                Text(
                  label,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w600,
                    color: foreground,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class OneUiStepper extends StatelessWidget {
  const OneUiStepper({
    super.key,
    required this.leftLabel,
    required this.leftEnabled,
    required this.onLeft,
    required this.centerText,
    this.centerWidth = 42,
    required this.rightLabel,
    required this.rightEnabled,
    required this.onRight,
    this.leftIcon,
    this.rightIcon,
  });

  final String leftLabel;
  final bool leftEnabled;
  final VoidCallback onLeft;
  final String centerText;
  final double centerWidth;
  final String rightLabel;
  final bool rightEnabled;
  final VoidCallback onRight;
  final AppIconId? leftIcon;
  final AppIconId? rightIcon;

  Widget _btn(String label, AppIconId? icon, bool enabled, VoidCallback onTap) {
    final fg = enabled ? OneUiColors.textPrimary : OneUiColors.textMuted;
    return Material(
      color: Colors.transparent,
      borderRadius: BorderRadius.circular(12),
      child: InkWell(
        onTap: enabled
            ? () {
                HapticFeedback.selectionClick();
                onTap();
              }
            : null,
        borderRadius: BorderRadius.circular(12),
        child: Container(
          width: 34,
          height: 30,
          decoration: BoxDecoration(
            color: const Color(0xFF22242C),
            borderRadius: BorderRadius.circular(12),
            border: Border.all(
              color: enabled
                  ? const Color(0xFF333642)
                  : const Color(0xFF23252D),
              width: 0.9,
            ),
          ),
          child: Center(
            child: icon != null
                ? AppIcon(icon, size: 15, color: fg)
                : Text(
                    label,
                    style: TextStyle(
                      fontSize: 15.5,
                      fontWeight: FontWeight.w600,
                      color: fg,
                    ),
                  ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(3),
      decoration: BoxDecoration(
        color: const Color(0xFF101115),
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: OneUiColors.cardBorder, width: 1),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          _btn(leftLabel, leftIcon, leftEnabled, onLeft),
          SizedBox(
            width: centerWidth,
            height: 30,
            child: Center(
              child: Text(
                centerText,
                style: const TextStyle(
                  fontSize: 13.5,
                  fontWeight: FontWeight.bold,
                  fontFeatures: [FontFeature.tabularFigures()],
                  color: OneUiColors.textPrimary,
                ),
              ),
            ),
          ),
          _btn(rightLabel, rightIcon, rightEnabled, onRight),
        ],
      ),
    );
  }
}

class DarknessMeter extends StatelessWidget {
  const DarknessMeter({
    super.key,
    required this.darkness,
    this.onSelect,
  });

  final int darkness;
  final ValueChanged<int>? onSelect;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: List.generate(9, (idx) {
        final level = idx + 1;
        final active = level <= darkness;
        return Expanded(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onSelect == null
                ? null
                : () {
                    HapticFeedback.selectionClick();
                    onSelect!(level);
                  },
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 6),
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 160),
                curve: Curves.easeOutCubic,
                height: 8,
                decoration: BoxDecoration(
                  color: active ? OneUiColors.blue : OneUiColors.chipSurface,
                  borderRadius: BorderRadius.circular(4),
                ),
              ),
            ),
          ),
        );
      }),
    );
  }
}
