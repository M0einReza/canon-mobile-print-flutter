import 'package:material_ui/material_ui.dart';

import 'oneui_components.dart';
import 'printer_logo.dart';

/// Header row: logo, title, and a live status pill.
///
/// Purely presentational — the status colour and badge text are driven from
/// the home state. No animation controllers of its own.
class HomeHeader extends StatelessWidget {
  const HomeHeader({
    super.key,
    required this.statusColor,
    required this.badgeText,
    this.onOpenLogs,
  });

  final Color statusColor;
  final String badgeText;
  final VoidCallback? onOpenLogs;

  @override
  Widget build(BuildContext context) {
    final statusCol = statusColor;
    return Row(
      children: [
        const MinimalPrinterLogo(size: 38, progress: 1.0),
        const SizedBox(width: 10),
        const Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Canon Mobile Print',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 20,
                  fontWeight: FontWeight.bold,
                  color: OneUiColors.textPrimary,
                ),
              ),
              Text(
                'Direct USB OTG • CAPT & UFR II LT',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 11.5,
                  color: OneUiColors.textSecondary,
                ),
              ),
            ],
          ),
        ),
        if (onOpenLogs != null) ...[
          IconButton(
            onPressed: onOpenLogs,
            tooltip: 'Print Logs',
            visualDensity: VisualDensity.compact,
            padding: const EdgeInsets.all(6),
            constraints: const BoxConstraints(minWidth: 34, minHeight: 34),
            icon: const Icon(
              Icons.terminal_rounded,
              size: 19,
              color: OneUiColors.textSecondary,
            ),
          ),
          const SizedBox(width: 4),
        ],
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 6),
          decoration: BoxDecoration(
            color: statusCol.withValues(alpha: 0.12),
            borderRadius: BorderRadius.circular(20),
            border: Border.all(
              color: statusCol.withValues(alpha: 0.34),
              width: 1,
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 7,
                height: 7,
                decoration: BoxDecoration(
                  color: statusCol,
                  shape: BoxShape.circle,
                  boxShadow: [
                    BoxShadow(
                      color: statusCol.withValues(alpha: 0.45),
                      blurRadius: 6,
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 7),
              Text(
                badgeText,
                style: TextStyle(
                  fontSize: 11.5,
                  fontWeight: FontWeight.w600,
                  color: statusCol,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
