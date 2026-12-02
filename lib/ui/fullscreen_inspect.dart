import 'dart:async';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../models/print_settings.dart';
import 'widgets/app_icons.dart';
import 'widgets/oneui_components.dart';

class ZoomableSheetViewport extends StatefulWidget {
  const ZoomableSheetViewport({
    super.key,
    required this.pngBytes,
    required this.pageKey,
    required this.aspectRatio,
    required this.controller,
    required this.maxScale,
    required this.doubleTapScale,
    required this.borderRadius,
    this.heroTag,
    this.onScaleChanged,
  });

  final Uint8List pngBytes;
  final int pageKey;
  final double aspectRatio;
  final TransformationController controller;
  final double maxScale;
  final double doubleTapScale;
  final double borderRadius;
  final String? heroTag;
  final ValueChanged<double>? onScaleChanged;

  @override
  State<ZoomableSheetViewport> createState() => _ZoomableSheetViewportState();
}

void _animateTransformation(
  AnimationController animCtrl,
  TransformationController txCtrl,
  Matrix4 target, {
  VoidCallback? onTick,
}) {
  final tween = Matrix4Tween(begin: txCtrl.value.clone(), end: target);
  final curved = CurvedAnimation(parent: animCtrl, curve: Curves.easeOutCubic);
  void listener() {
    txCtrl.value = tween.evaluate(curved);
    onTick?.call();
  }

  animCtrl.stop();
  animCtrl.reset();
  animCtrl.addListener(listener);
  animCtrl.forward().whenCompleteOrCancel(() {
    animCtrl.removeListener(listener);
    curved.dispose();
  });
}

class _ZoomableSheetViewportState extends State<ZoomableSheetViewport>
    with SingleTickerProviderStateMixin {
  late final AnimationController _zoomAnim;
  double _currentScale = 1.0;

  @override
  void initState() {
    super.initState();
    _zoomAnim = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 210),
    );
    widget.controller.addListener(_onMatrixChanged);
  }

  @override
  void didUpdateWidget(covariant ZoomableSheetViewport oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onMatrixChanged);
      widget.controller.addListener(_onMatrixChanged);
    }
  }

  @override
  void dispose() {
    _zoomAnim.dispose();
    widget.controller.removeListener(_onMatrixChanged);
    super.dispose();
  }

  void _onMatrixChanged() {
    final s = widget.controller.value.getMaxScaleOnAxis();
    if ((s - _currentScale).abs() > 0.01) {
      _currentScale = s;
      widget.onScaleChanged?.call(s);
    }
  }

  void _handleDoubleTap(TapDownDetails details, BoxConstraints box) {
    final nextScale = _currentScale > 1.3 ? 1.0 : widget.doubleTapScale;
    final Matrix4 target;
    if (nextScale <= 1.01) {
      target = Matrix4.identity();
    } else {
      final focal = details.localPosition;
      final dx = (-focal.dx * (nextScale - 1.0)).clamp(
        -(box.maxWidth * (nextScale - 1.0)),
        0.0,
      );
      final dy = (-focal.dy * (nextScale - 1.0)).clamp(
        -(box.maxHeight * (nextScale - 1.0)),
        0.0,
      );
      target = Matrix4.diagonal3Values(nextScale, nextScale, 1.0)
        ..setTranslationRaw(dx, dy, 0.0);
    }
    _animateTransformation(_zoomAnim, widget.controller, target);
  }

  @override
  Widget build(BuildContext context) {
    Widget sheet = RepaintBoundary(
      child: AspectRatio(
        aspectRatio: 1.0 / widget.aspectRatio,
        child: Container(
          color: Colors.white,
          padding: const EdgeInsets.all(4),
          child: AnimatedSwitcher(
            duration: const Duration(milliseconds: 150),
            child: Image.memory(
              widget.pngBytes,
              key: ValueKey(widget.pageKey),
              fit: BoxFit.contain,
              filterQuality: FilterQuality.medium,
              gaplessPlayback: true,
            ),
          ),
        ),
      ),
    );
    if (widget.heroTag != null) {
      sheet = Hero(tag: widget.heroTag!, child: sheet);
    }

    return ClipRRect(
      borderRadius: BorderRadius.circular(widget.borderRadius),
      child: Container(
        color: const Color(0xFF0B0B0D),
        child: LayoutBuilder(
          builder: (context, constraints) {
            TapDownDetails? doubleTapDetails;
            return GestureDetector(
              behavior: HitTestBehavior.opaque,
              onDoubleTapDown: (d) => doubleTapDetails = d,
              onDoubleTap: () {
                if (doubleTapDetails != null) {
                  _handleDoubleTap(doubleTapDetails!, constraints);
                }
              },
              child: InteractiveViewer(
                transformationController: widget.controller,
                minScale: 1.0,
                maxScale: widget.maxScale,
                panEnabled: true,
                scaleEnabled: true,
                boundaryMargin: EdgeInsets.zero,
                child: Center(child: sheet),
              ),
            );
          },
        ),
      ),
    );
  }
}

class FullscreenInspectPage extends StatefulWidget {
  const FullscreenInspectPage({
    super.key,
    required this.initialPng,
    required this.initialPage,
    required this.totalPages,
    required this.settings,
    required this.onChangePage,
    required this.previewStream,
  });

  final Uint8List initialPng;
  final int initialPage;
  final int totalPages;
  final PrintSettings settings;
  final Future<Uint8List?> Function(int nextPage) onChangePage;
  final Stream<(int, Uint8List)> previewStream;

  @override
  State<FullscreenInspectPage> createState() => _FullscreenInspectPageState();
}

class _FullscreenInspectPageState extends State<FullscreenInspectPage>
    with SingleTickerProviderStateMixin {
  final TransformationController _ctrl = TransformationController();
  final GlobalKey _viewportKey = GlobalKey();
  late final AnimationController _zoomAnim;
  StreamSubscription<(int, Uint8List)>? _previewSub;
  late Uint8List _png;
  late int _page;
  double _zoom = 1.0;

  @override
  void initState() {
    super.initState();
    _zoomAnim = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 220),
    );
    _png = widget.initialPng;
    _page = widget.initialPage;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final routeAnim = ModalRoute.of(context)?.animation;
      if (routeAnim == null || routeAnim.status == AnimationStatus.completed) {
        _setZoomPreset(2.0);
      } else {
        void onStatus(AnimationStatus status) {
          if (status == AnimationStatus.completed) {
            routeAnim.removeStatusListener(onStatus);
            if (mounted) _setZoomPreset(2.0);
          }
        }

        routeAnim.addStatusListener(onStatus);
      }
    });
    _previewSub = widget.previewStream.listen((event) {
      if (!mounted) return;
      setState(() {
        _page = event.$1;
        _png = event.$2;
      });
    });
  }

  @override
  void dispose() {
    _zoomAnim.dispose();
    _previewSub?.cancel();
    _ctrl.dispose();
    super.dispose();
  }

  void _setZoomPreset(double z) {
    final Matrix4 target;
    if (z <= 1.01) {
      target = Matrix4.identity();
      setState(() => _zoom = 1.0);
    } else {
      final box = _viewportKey.currentContext?.findRenderObject() as RenderBox?;
      final size = MediaQuery.sizeOf(context);
      final vw = box?.size.width ?? (size.width - 20).clamp(240.0, 2000.0);
      final vh = box?.size.height ?? (size.height - 150).clamp(300.0, 2000.0);
      target = Matrix4.diagonal3Values(z, z, 1.0)
        ..setTranslationRaw((vw - vw * z) * 0.5, (vh - vh * z) * 0.5, 0.0);
      setState(() => _zoom = z);
    }
    _animateTransformation(_zoomAnim, _ctrl, target);
  }

  String _pageLabel() {
    final step = widget.settings.nup.count;
    final start = _page.clamp(0, (widget.totalPages - 1).clamp(0, 100000));
    final end = (start + step).clamp(1, widget.totalPages);
    if (end - start > 1) {
      return '${start + 1}-$end/${widget.totalPages}';
    }
    return '${start + 1}/${widget.totalPages}';
  }

  @override
  Widget build(BuildContext context) {
    final step = widget.settings.nup.count;
    final sheetEnd = (_page + step).clamp(1, widget.totalPages);

    return Scaffold(
      backgroundColor: OneUiColors.bgBlack,
      body: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(10),
          child: Column(
            children: [
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Row(
                    children: [1.0, 2.0, 3.0, 4.0].map((z) {
                      return Padding(
                        padding: const EdgeInsets.only(right: 6),
                        child: OneUiChip(
                          label: '${z.toInt()}x',
                          active: (_zoom - z).abs() < 0.2,
                          onTap: () => _setZoomPreset(z),
                        ),
                      );
                    }).toList(),
                  ),
                  OneUiSolidButton(
                    label: 'Done',
                    background: OneUiColors.blue,
                    foreground: OneUiColors.textPrimary,
                    onTap: () => Navigator.of(context).pop(_page),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              Expanded(
                child: ZoomableSheetViewport(
                  key: _viewportKey,
                  pngBytes: _png,
                  pageKey: _page,
                  heroTag: 'sheet-preview',
                  aspectRatio: widget.settings.paper.aspectRatioFor(
                    widget.settings.model,
                  ),
                  controller: _ctrl,
                  maxScale: 6.0,
                  doubleTapScale: 2.5,
                  borderRadius: 22,
                  onScaleChanged: (s) {
                    if (mounted) setState(() => _zoom = s);
                  },
                ),
              ),
              const SizedBox(height: 8),
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Text(
                    '${(_zoom * 100).round()}%  •  Pinch, Drag or Double-tap',
                    style: const TextStyle(
                      fontSize: 12,
                      color: OneUiColors.textSecondary,
                    ),
                  ),
                  if (widget.totalPages > 1)
                    OneUiStepper(
                      leftLabel: '<',
                      leftIcon: AppIconId.chevronLeft,
                      leftEnabled: _page > 0,
                      onLeft: () async {
                        final target = (_page - step).clamp(
                          0,
                          widget.totalPages - 1,
                        );
                        final png = await widget.onChangePage(target);
                        if (!mounted || png == null) return;
                        setState(() {
                          _page = target;
                          _png = png;
                        });
                      },
                      centerText: _pageLabel(),
                      centerWidth: step > 1 ? 68 : 54,
                      rightLabel: '>',
                      rightIcon: AppIconId.chevronRight,
                      rightEnabled: sheetEnd < widget.totalPages,
                      onRight: () async {
                        final target = _page + step;
                        if (target >= widget.totalPages) return;
                        final png = await widget.onChangePage(target);
                        if (!mounted || png == null) return;
                        setState(() {
                          _page = target;
                          _png = png;
                        });
                      },
                    ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
