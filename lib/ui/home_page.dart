import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/print_settings.dart';
import '../services/canon_bridge.dart';
import 'fullscreen_inspect.dart';
import 'widgets/app_icons.dart';
import 'widgets/home_header.dart';
import 'widgets/launch_splash.dart';
import 'widgets/oneui_components.dart';
import 'widgets/printer_logo.dart';

enum _SettingsTab { quick, quality, rangeCrop }

enum _JobPhase { idle, rendering, sending, done, failed }

class CanonPrintHomePage extends StatefulWidget {
  const CanonPrintHomePage({super.key});

  @override
  State<CanonPrintHomePage> createState() => _CanonPrintHomePageState();
}

class _CanonPrintHomePageState extends State<CanonPrintHomePage>
    with TickerProviderStateMixin {
  PrintSettings _settings = const PrintSettings();
  _SettingsTab _activeTab = _SettingsTab.quick;
  int _tabDir = 1;
  _JobPhase _phase = _JobPhase.idle;
  int _progressPct = 0;

  LoadedDocumentInfo? _doc;
  String? _loadingDocName;
  Uint8List? _previewPng;
  int _previewPage = 0;
  int _previewSeq = 0;

  final TextEditingController _rangeCtrl = TextEditingController(text: 'all');
  String? _rangeError;

  int? _detectedDeviceId;
  bool _usbConnected = false;
  bool _usbPermission = false;
  bool _isScanningUsb = false;
  int _scanCount = 0;
  String? _scanBadge;
  bool _scanBadgeOk = false;
  String _statusMessage =
      'Connect Canon printer via USB OTG or pick a document';

  bool _splashVisible = true;
  late final AnimationController _splashAnim;
  late final AnimationController _loadPulseAnim;
  final StreamController<(int, Uint8List)> _inspectStream =
      StreamController<(int, Uint8List)>.broadcast();
  StreamSubscription<CanonBridgeEvent>? _eventSub;

  @override
  void initState() {
    super.initState();
    _splashAnim =
        AnimationController(
            vsync: this,
            duration: const Duration(milliseconds: 780),
          )
          ..addListener(() => setState(() {}))
          ..forward().whenComplete(() {
            if (mounted) setState(() => _splashVisible = false);
          });

    _loadPulseAnim = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 900),
    )..repeat(reverse: true);

    _eventSub = CanonBridge.events.listen(_handleBridgeEvent);
    _bootstrap();
  }

  @override
  void dispose() {
    _eventSub?.cancel();
    _splashAnim.dispose();
    _loadPulseAnim.dispose();
    _rangeCtrl.dispose();
    _inspectStream.close();
    super.dispose();
  }

  Future<void> _bootstrap() async {
    final loadedPrefs = await CanonBridge.loadPrefs();
    if (!mounted) return;
    setState(() => _settings = loadedPrefs);

    await _scanUsb(silentEmpty: true, fromBroadcast: false);

    try {
      final pending = await CanonBridge.takePendingDocument();
      if (pending != null && mounted) {
        _applyLoadedDoc(pending);
      }
    } catch (e) {
      if (mounted) {
        setState(() => _statusMessage = 'Open error: $e');
      }
    }
  }

  void _handleBridgeEvent(CanonBridgeEvent event) {
    if (!mounted) return;
    switch (event) {
      case UsbChangedEvent():
        _scanUsb(silentEmpty: false, fromBroadcast: true);
      case DocumentLoadingEvent():
        setState(() {
          _loadingDocName = event.name;
          _statusMessage = 'Preparing document preview...';
        });
      case DocumentOpenedEvent():
        if (event.error != null) {
          final errMsg = event.error!;
          setState(() {
            _loadingDocName = null;
            _statusMessage = 'Load error: $errMsg';
          });
          ScaffoldMessenger.of(context)
            ..hideCurrentSnackBar()
            ..showSnackBar(
              SnackBar(
                content: Text('Could not open file: $errMsg'),
                behavior: SnackBarBehavior.floating,
              ),
            );
        } else if (event.doc != null) {
          _applyLoadedDoc(event.doc!);
        }
      case PrintProgressEvent():
        setState(() {
          _phase = event.pct <= 10 ? _JobPhase.rendering : _JobPhase.sending;
          _progressPct = event.pct;
          _statusMessage = event.message;
        });
      case RecoverableErrorEvent():
        // Native recovered, but the user should still see the failure.
        setState(() {
          _statusMessage = '${event.where} failed: ${event.message}';
        });
    }
  }

  void _applyLoadedDoc(LoadedDocumentInfo doc) {
    setState(() {
      _doc = doc;
      _loadingDocName = null;
      _previewPage = 0;
      _rangeError = null;
      _phase = _JobPhase.idle;
      _statusMessage =
          'Loaded ${summarizeFilename(doc.name, 22)} (${doc.pageCount} page(s))';
    });
    _refreshPreview();
  }

  Future<void> _scanUsb({
    required bool silentEmpty,
    required bool fromBroadcast,
  }) async {
    final wasConnected = _usbConnected || _detectedDeviceId != null;
    try {
      final printers = await CanonBridge.scanPrinters();
      if (!mounted) return;

      if (printers.isNotEmpty) {
        final p = printers.first;
        final nextMsg = p.hasPermission
            ? 'Connected: ${p.deviceName}'
            : 'Found ${p.deviceName} — Grant USB access';
        final nextBadge = p.hasPermission
            ? 'Ready: ${p.model.shortName}'
            : 'Found ${p.model.shortName}';
        setState(() {
          _isScanningUsb = false;
          _settings = _settings.copyWith(model: p.model);
          _detectedDeviceId = p.deviceId;
          _usbConnected = true;
          _usbPermission = p.hasPermission;
          _scanBadge = nextBadge;
          _scanBadgeOk = true;
          if (_phase != _JobPhase.sending && _phase != _JobPhase.rendering) {
            _phase = _JobPhase.idle;
            _statusMessage = nextMsg;
          }
        });
        CanonBridge.savePrefs(_settings);
        _refreshPreview();
        if (p.hasPermission &&
            _phase != _JobPhase.sending &&
            _phase != _JobPhase.rendering) {
          _refreshPrinterStatus(p.deviceId, p.model);
        }
        return;
      }

      if (fromBroadcast && !wasConnected) return;
      if (fromBroadcast && wasConnected) {
        setState(() {
          _isScanningUsb = false;
          _detectedDeviceId = null;
          _usbConnected = false;
          _usbPermission = false;
          _scanBadge = 'Disconnected';
          _scanBadgeOk = false;
          if (_phase != _JobPhase.sending && _phase != _JobPhase.rendering) {
            _phase = _JobPhase.idle;
            _statusMessage = 'USB printer disconnected';
          }
        });
        return;
      }

      if (silentEmpty) return;
      setState(() {
        _isScanningUsb = false;
        _detectedDeviceId = null;
        _usbConnected = false;
        _usbPermission = false;
        _scanBadge = _scanCount > 1
            ? 'No printer found ($_scanCount)'
            : 'No printer found';
        _scanBadgeOk = false;
        _statusMessage = 'No Canon USB printer found on OTG';
      });
    } catch (e) {
      if (!mounted || silentEmpty || fromBroadcast) return;
      setState(() {
        _isScanningUsb = false;
        _scanBadge = 'USB check failed';
        _scanBadgeOk = false;
        _statusMessage = 'USB error: $e';
      });
    }
  }

  Future<void> _onManualScanTap() async {
    setState(() {
      _isScanningUsb = true;
      _scanCount += 1;
      _scanBadge = 'Scanning OTG...';
      _scanBadgeOk = false;
      _statusMessage = 'Scanning USB OTG...';
    });
    await Future<void>.delayed(const Duration(milliseconds: 220));
    if (!mounted) return;
    await _scanUsb(silentEmpty: false, fromBroadcast: false);
  }

  Future<void> _onGrantUsbTap(int deviceId) async {
    try {
      final alreadyGranted = await CanonBridge.requestPermission(deviceId);
      if (!mounted) return;
      if (alreadyGranted) {
        setState(() {
          _usbPermission = true;
          _scanBadge = 'USB Ready';
          _scanBadgeOk = true;
          _statusMessage = 'USB permission granted — Checking printer...';
        });
        await _refreshPrinterStatus(deviceId, _settings.model);
      } else {
        setState(() {
          _scanBadge = 'Needs approval';
          _scanBadgeOk = false;
          _statusMessage = 'Approve USB dialog to continue';
        });
      }
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _scanBadge = 'Permission failed';
        _scanBadgeOk = false;
        _statusMessage = 'Permission error: $e';
      });
    }
  }

  Future<Uint8List?> _renderSheet(int sheetStartPage) async {
    if (_doc == null) return null;
    final seq = ++_previewSeq;
    final bytes = await CanonBridge.renderPreviewPng(
      sheetStartPage: sheetStartPage,
      settings: _settings,
      useLoadedDoc: true,
      seq: seq,
    );
    if (!mounted || seq != _previewSeq || bytes == null) return bytes;
    setState(() => _previewPng = bytes);
    _inspectStream.add((sheetStartPage, bytes));
    return bytes;
  }

  void _refreshPreview() {
    if (_doc != null) {
      _renderSheet(_previewPage);
    }
  }

  void _updateSettings(
    PrintSettings next, {
    bool persist = true,
    bool reRender = true,
  }) {
    setState(() => _settings = next);
    if (persist) CanonBridge.savePrefs(next);
    if (reRender) _refreshPreview();
  }

  Future<void> _setRangeText(String val) async {
    _rangeCtrl.value = TextEditingValue(
      text: val,
      selection: TextSelection.collapsed(offset: val.length),
    );
    final docPages = _doc?.pageCount ?? 1;
    final err = await CanonBridge.validatePageRange(val, docPages);
    if (!mounted) return;
    setState(() {
      _settings = _settings.copyWith(pageRange: val);
      _rangeError = err;
    });
  }

  Future<void> _refreshPrinterStatus(int deviceId, PrinterModel model) async {
    try {
      final (ok, msg) = await CanonBridge.checkPrinterStatus(deviceId, model);
      if (!mounted) return;
      setState(() {
        _scanBadge = ok ? 'Ready: ${model.shortName}' : msg;
        _scanBadgeOk = ok;
        if (_phase != _JobPhase.sending && _phase != _JobPhase.rendering) {
          _statusMessage = ok ? 'Connected (${model.shortName}) — $msg' : msg;
        }
      });
    } catch (_) {}
  }

  String _friendlyError(Object e) {
    if (e is PlatformException) {
      return e.message ?? e.code;
    }
    return e.toString().replaceFirst('Exception: ', '');
  }

  Future<void> _showPrintErrorDialog(String message, int deviceId) async {
    if (!mounted) return;
    final retry = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: OneUiColors.cardSurface,
        title: const Row(
          children: [
            Icon(Icons.error_outline_rounded, color: OneUiColors.red),
            SizedBox(width: 8),
            Text(
              'Printer Error',
              style: TextStyle(color: OneUiColors.textPrimary, fontSize: 17),
            ),
          ],
        ),
        content: Text(
          message,
          style: const TextStyle(
            color: OneUiColors.textSecondary,
            fontSize: 14,
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: const Text(
              'Cancel',
              style: TextStyle(color: OneUiColors.textSecondary),
            ),
          ),
          FilledButton(
            style: FilledButton.styleFrom(backgroundColor: OneUiColors.amber),
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text(
              'Retry',
              style: TextStyle(
                color: OneUiColors.bgBlack,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
        ],
      ),
    );
    if (!mounted) return;
    if (retry == true) {
      _startPrintJob(deviceId);
    } else {
      setState(() {
        _phase = _JobPhase.idle;
        _progressPct = 0;
        _statusMessage = 'Print cancelled';
      });
    }
  }

  Future<bool> _showManualDuplexFlipDialog(
    int oddSheets,
    int evenSheets,
  ) async {
    if (!mounted) return false;
    final cont = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (ctx) => AlertDialog(
        backgroundColor: OneUiColors.cardSurface,
        title: const Row(
          children: [
            Icon(Icons.flip_to_back_rounded, color: OneUiColors.blue),
            SizedBox(width: 8),
            Text(
              'Manual Duplex — Pass 2',
              style: TextStyle(color: OneUiColors.textPrimary, fontSize: 16.5),
            ),
          ],
        ),
        content: Text(
          'Pass 1 complete ($oddSheets odd sheet(s) printed).\n\n'
          'Take the printed stack, flip it without rotating, place it back in the tray, then tap Continue to print $evenSheets even sheet(s).',
          style: const TextStyle(
            color: OneUiColors.textSecondary,
            fontSize: 13.5,
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: const Text(
              'Cancel',
              style: TextStyle(color: OneUiColors.textSecondary),
            ),
          ),
          FilledButton(
            style: FilledButton.styleFrom(backgroundColor: OneUiColors.blue),
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text(
              'Continue',
              style: TextStyle(
                color: OneUiColors.textPrimary,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
        ],
      ),
    );
    return cont == true;
  }

  Future<void> _openPrintLogsSheet() async {
    var logs = await CanonBridge.getPrintLogs();
    if (!mounted) return;
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: OneUiColors.cardSurface,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(24)),
      ),
      builder: (sheetCtx) {
        return StatefulBuilder(
          builder: (ctx, setSheetState) {
            final display = logs.trim().isEmpty
                ? 'No print logs yet. Run a print job to capture diagnostics.'
                : logs;
            return SafeArea(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 14, 16, 16),
                child: SizedBox(
                  height: MediaQuery.of(ctx).size.height * 0.65,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Row(
                        children: [
                          const Icon(
                            Icons.terminal_rounded,
                            size: 20,
                            color: OneUiColors.textPrimary,
                          ),
                          const SizedBox(width: 8),
                          const Expanded(
                            child: Text(
                              'Print Logs',
                              style: TextStyle(
                                fontSize: 17,
                                fontWeight: FontWeight.w700,
                                color: OneUiColors.textPrimary,
                              ),
                            ),
                          ),
                          TextButton.icon(
                            onPressed: logs.trim().isEmpty
                                ? null
                                : () async {
                                    await Clipboard.setData(
                                      ClipboardData(text: logs),
                                    );
                                    if (!mounted) return;
                                    ScaffoldMessenger.of(context).showSnackBar(
                                      const SnackBar(
                                        content: Text('Logs copied'),
                                      ),
                                    );
                                  },
                            icon: const Icon(Icons.copy_rounded, size: 16),
                            label: const Text('Copy'),
                          ),
                          IconButton(
                            tooltip: 'Refresh',
                            onPressed: () async {
                              final fresh = await CanonBridge.getPrintLogs();
                              if (!ctx.mounted) return;
                              setSheetState(() => logs = fresh);
                            },
                            icon: const Icon(Icons.refresh_rounded, size: 19),
                          ),
                          IconButton(
                            tooltip: 'Clear',
                            onPressed: () async {
                              await CanonBridge.clearPrintLogs();
                              if (!ctx.mounted) return;
                              setSheetState(() => logs = '');
                            },
                            icon: const Icon(
                              Icons.delete_outline_rounded,
                              size: 19,
                            ),
                          ),
                          IconButton(
                            tooltip: 'Close',
                            onPressed: () => Navigator.of(ctx).pop(),
                            icon: const Icon(Icons.close_rounded, size: 19),
                          ),
                        ],
                      ),
                      const SizedBox(height: 10),
                      Expanded(
                        child: Container(
                          padding: const EdgeInsets.all(12),
                          decoration: BoxDecoration(
                            color: OneUiColors.bgBlack,
                            borderRadius: BorderRadius.circular(14),
                            border: Border.all(
                              color: OneUiColors.cardBorder,
                              width: 1,
                            ),
                          ),
                          child: Directionality(
                            textDirection: TextDirection.ltr,
                            child: SingleChildScrollView(
                              child: SelectableText(
                                display,
                                style: const TextStyle(
                                  fontFamily: 'monospace',
                                  fontSize: 12,
                                  height: 1.45,
                                  color: OneUiColors.textPrimary,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
        );
      },
    );
  }

  Future<void> _startPrintJob(int deviceId) async {
    final docPages = _doc?.pageCount ?? 1;
    final err = await CanonBridge.validatePageRange(
      _settings.pageRange,
      docPages,
    );
    if (!mounted) return;
    if (err != null) {
      setState(() {
        _rangeError = err;
        _activeTab = _SettingsTab.rangeCrop;
        _statusMessage = err;
      });
      return;
    }

    if (_settings.manualDuplex) {
      final allPages = await CanonBridge.expandPageRange(
        _settings.pageRange,
        docPages,
      );
      if (!mounted) return;
      if (allPages != null && allPages.isNotEmpty) {
        final ordered = _settings.pageOrder == PageOrder.reverse
            ? allPages.reversed.toList()
            : allPages;
        final step = _settings.nup.count;
        final sheets = <List<int>>[];
        for (var i = 0; i < ordered.length; i += step) {
          sheets.add(ordered.sublist(i, (i + step).clamp(0, ordered.length)));
        }
        if (sheets.length >= 2) {
          final oddPages = <int>[];
          final evenPages = <int>[];
          for (var s = 0; s < sheets.length; s++) {
            if (s.isEven) {
              oddPages.addAll(sheets[s]);
            } else {
              evenPages.addAll(sheets[s]);
            }
          }
          final oddCount = (sheets.length + 1) ~/ 2;
          final evenCount = sheets.length ~/ 2;
          final pass1Settings = _settings.copyWith(
            pageRange: oddPages.join(','),
            pageOrder: PageOrder.forward,
          );
          final pass2Settings = _settings.copyWith(
            pageRange: evenPages.join(','),
            pageOrder: PageOrder.forward,
          );
          setState(() {
            _rangeError = null;
            _phase = _JobPhase.rendering;
            _progressPct = 10;
            _statusMessage = 'Manual Duplex Pass 1 (odd sheets)...';
          });
          try {
            await CanonBridge.startPrintJob(
              deviceId: deviceId,
              settings: pass1Settings,
              useLoadedDoc: _doc != null,
            );
          } catch (e) {
            if (!mounted) return;
            final clean = _friendlyError(e);
            setState(() {
              _phase = _JobPhase.failed;
              _progressPct = 0;
              _statusMessage = clean;
            });
            _showPrintErrorDialog(clean, deviceId);
            return;
          }
          if (!mounted) return;
          final cont = await _showManualDuplexFlipDialog(oddCount, evenCount);
          if (!mounted) return;
          if (!cont) {
            setState(() {
              _phase = _JobPhase.idle;
              _progressPct = 0;
              _statusMessage = 'Manual duplex stopped after Pass 1';
            });
            return;
          }
          setState(() {
            _phase = _JobPhase.rendering;
            _progressPct = 10;
            _statusMessage = 'Manual Duplex Pass 2 (even sheets)...';
          });
          try {
            final msg = await CanonBridge.startPrintJob(
              deviceId: deviceId,
              settings: pass2Settings,
              useLoadedDoc: _doc != null,
            );
            if (!mounted) return;
            setState(() {
              _phase = _JobPhase.done;
              _progressPct = 100;
              _statusMessage = msg;
            });
          } catch (e) {
            if (!mounted) return;
            final clean = _friendlyError(e);
            setState(() {
              _phase = _JobPhase.failed;
              _progressPct = 0;
              _statusMessage = clean;
            });
            _showPrintErrorDialog(clean, deviceId);
          }
          return;
        }
      }
    }

    setState(() {
      _rangeError = null;
      _phase = _JobPhase.rendering;
      _progressPct = 10;
      _statusMessage = 'Rendering for ${_settings.model.shortName}...';
    });

    try {
      final resultMsg = await CanonBridge.startPrintJob(
        deviceId: deviceId,
        settings: _settings,
        useLoadedDoc: _doc != null,
      );
      if (!mounted) return;
      setState(() {
        _phase = _JobPhase.done;
        _progressPct = 100;
        _statusMessage = resultMsg;
      });
    } catch (e) {
      if (!mounted) return;
      final clean = _friendlyError(e);
      setState(() {
        _phase = _JobPhase.failed;
        _progressPct = 0;
        _statusMessage = clean;
      });
      _showPrintErrorDialog(clean, deviceId);
    }
  }

  Future<void> _openFullscreenInspect() async {
    final png = _previewPng;
    final doc = _doc;
    if (png == null || doc == null) return;
    final returnedPage = await Navigator.of(context).push<int>(
      PageRouteBuilder<int>(
        transitionDuration: const Duration(milliseconds: 240),
        reverseTransitionDuration: const Duration(milliseconds: 200),
        pageBuilder: (_, _, _) => FullscreenInspectPage(
          initialPng: png,
          initialPage: _previewPage,
          totalPages: doc.pageCount,
          settings: _settings,
          previewStream: _inspectStream.stream,
          onChangePage: (nextPage) async {
            _previewPage = nextPage;
            return _renderSheet(nextPage);
          },
        ),
        transitionsBuilder: (_, anim, _, child) =>
            FadeTransition(opacity: anim, child: child),
      ),
    );
    if (mounted && returnedPage != null && returnedPage != _previewPage) {
      setState(() => _previewPage = returnedPage);
    }
  }

  String _pageStepperLabel(int totalPages) {
    final step = _settings.nup.count;
    final start = _previewPage.clamp(0, (totalPages - 1).clamp(0, 100000));
    final end = (start + step).clamp(1, totalPages);
    return end - start > 1
        ? '${start + 1}-$end/$totalPages'
        : '${start + 1}/$totalPages';
  }

  String _summaryText() {
    final parts = <String>[
      if (_settings.model == PrinterModel.mf4120 &&
          _settings.paper == PaperType.envelope)
        _settings.envelopeSize.label
      else
        _settings.paper.label,
      '600 DPI',
      '${_settings.copies}x',
      if (_doc == null) 'Test',
      if (_settings.nup != NUpMode.one) _settings.nup.label,
      if (_settings.effectiveTonerSave) 'TS',
      if (_settings.darkness != 5) 'D${_settings.darkness}',
      if (!_settings.crop.isFull) 'Crop',
    ];
    return parts.join(' • ');
  }

  Color _statusColor() => switch (_phase) {
    _JobPhase.rendering || _JobPhase.sending => OneUiColors.blue,
    _JobPhase.done => OneUiColors.green,
    _JobPhase.failed => OneUiColors.red,
    _JobPhase.idle =>
      _usbConnected && _usbPermission
          ? OneUiColors.green
          : (_usbConnected ? OneUiColors.amber : OneUiColors.textSecondary),
  };

  String _badgeText() => switch (_phase) {
    _JobPhase.rendering => 'Rendering',
    _JobPhase.sending => 'Sending',
    _JobPhase.done => 'Printed',
    _JobPhase.failed => 'Failed',
    _JobPhase.idle =>
      _usbConnected && _usbPermission
          ? 'OTG Ready'
          : (_usbConnected ? 'Grant USB' : 'Standby'),
  };

  @override
  Widget build(BuildContext context) {
    final isPrinting =
        _phase == _JobPhase.rendering || _phase == _JobPhase.sending;
    final canPrint =
        _usbConnected && _usbPermission && _detectedDeviceId != null;
    final statusCol = _statusColor();
    final doc = _doc;

    return Scaffold(
      backgroundColor: OneUiColors.bgBlack,
      body: Stack(
        fit: StackFit.expand,
        children: [
          SafeArea(
            child: Column(
              children: [
                Expanded(
                  child: SingleChildScrollView(
                    physics: const BouncingScrollPhysics(),
                    padding: const EdgeInsets.fromLTRB(16, 12, 16, 18),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        HomeHeader(
                          statusColor: statusCol,
                          badgeText: _badgeText(),
                          onOpenLogs: _openPrintLogsSheet,
                        ),
                        const SizedBox(height: 14),
                        _buildPrinterCard(),
                        const SizedBox(height: 12),
                        _buildDocumentCard(doc),
                        const SizedBox(height: 12),
                        _buildSettingsCard(doc?.pageCount ?? 1),
                      ],
                    ),
                  ),
                ),
                _buildBottomBar(isPrinting, canPrint, statusCol),
              ],
            ),
          ),
          if (_splashVisible)
            LaunchSplash(
              animation: _splashAnim,
              onDismiss: () => setState(() => _splashVisible = false),
            ),
        ],
      ),
    );
  }

  Widget _buildPrinterCard() {
    return OneUiCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: PrinterModel.values.map((m) {
              final active = _settings.model == m;
              return Expanded(
                child: Padding(
                  padding: EdgeInsets.only(
                    right: m == PrinterModel.lbp1120 ? 5 : 0,
                    left: m == PrinterModel.mf4120 ? 5 : 0,
                  ),
                  child: Material(
                    color: Colors.transparent,
                    borderRadius: BorderRadius.circular(18),
                    child: InkWell(
                      onTap: () {
                        HapticFeedback.selectionClick();
                        _updateSettings(_settings.copyWith(model: m));
                      },
                      borderRadius: BorderRadius.circular(18),
                      child: AnimatedContainer(
                        duration: const Duration(milliseconds: 180),
                        curve: Curves.easeOutCubic,
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 11,
                        ),
                        decoration: BoxDecoration(
                          gradient: active
                              ? const LinearGradient(
                                  begin: Alignment.topLeft,
                                  end: Alignment.bottomRight,
                                  colors: [
                                    Color(0xFF19335A),
                                    Color(0xFF12233E),
                                  ],
                                )
                              : const LinearGradient(
                                  begin: Alignment.topLeft,
                                  end: Alignment.bottomRight,
                                  colors: [
                                    Color(0xFF1F2128),
                                    Color(0xFF1A1B21),
                                  ],
                                ),
                          borderRadius: BorderRadius.circular(18),
                          border: Border.all(
                            color: active
                                ? OneUiColors.blue
                                : const Color(0xFF2B2D36),
                            width: active ? 1.4 : 1.0,
                          ),
                          boxShadow: active
                              ? [
                                  BoxShadow(
                                    color: OneUiColors.blue.withValues(
                                      alpha: 0.16,
                                    ),
                                    blurRadius: 10,
                                    offset: const Offset(0, 3),
                                  ),
                                ]
                              : null,
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              children: [
                                Expanded(
                                  child: Text(
                                    m.shortName,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: 14.5,
                                      fontWeight: FontWeight.w600,
                                      color: active
                                          ? OneUiColors.textPrimary
                                          : OneUiColors.textSecondary,
                                    ),
                                  ),
                                ),
                                Container(
                                  width: 8,
                                  height: 8,
                                  decoration: BoxDecoration(
                                    shape: BoxShape.circle,
                                    color: active
                                        ? OneUiColors.blue
                                        : const Color(0xFF3E4250),
                                    boxShadow: active
                                        ? [
                                            BoxShadow(
                                              color: OneUiColors.blue
                                                  .withValues(alpha: 0.5),
                                              blurRadius: 6,
                                            ),
                                          ]
                                        : null,
                                  ),
                                ),
                              ],
                            ),
                            const SizedBox(height: 2),
                            Text(
                              m.subtitle,
                              style: TextStyle(
                                fontSize: 11.5,
                                color: active
                                    ? OneUiColors.blue
                                    : OneUiColors.textMuted,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              );
            }).toList(),
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              OneUiChip(
                label: _isScanningUsb ? 'Scanning...' : 'Scan USB OTG',
                icon: AppIconId.usb,
                active: _isScanningUsb || _usbConnected,
                onTap: _onManualScanTap,
              ),
              if (_scanBadge != null) ...[
                const SizedBox(width: 8),
                Expanded(
                  child: GestureDetector(
                    onTap: (_detectedDeviceId != null && _usbPermission)
                        ? () => _refreshPrinterStatus(
                            _detectedDeviceId!,
                            _settings.model,
                          )
                        : null,
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 10,
                        vertical: 7,
                      ),
                      decoration: BoxDecoration(
                        color: const Color(0xFF12141B),
                        borderRadius: BorderRadius.circular(14),
                        border: Border.all(
                          color: _isScanningUsb
                              ? OneUiColors.blue.withValues(alpha: 0.65)
                              : (_scanBadgeOk
                                    ? OneUiColors.green.withValues(alpha: 0.34)
                                    : const Color(0xFF2B2D36)),
                        ),
                      ),
                      child: Text(
                        '● $_scanBadge',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w500,
                          color: _isScanningUsb
                              ? OneUiColors.blue
                              : (_scanBadgeOk
                                    ? OneUiColors.green
                                    : OneUiColors.amber),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
              if (_detectedDeviceId != null && !_usbPermission) ...[
                const SizedBox(width: 8),
                OneUiSolidButton(
                  label: 'Grant USB',
                  icon: AppIconId.usb,
                  background: OneUiColors.blue,
                  foreground: OneUiColors.textPrimary,
                  onTap: () => _onGrantUsbTap(_detectedDeviceId!),
                ),
              ],
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildDocumentCard(LoadedDocumentInfo? doc) {
    final step = _settings.nup.count;
    final sheetEnd = doc != null
        ? (_previewPage + step).clamp(1, doc.pageCount)
        : 1;

    return OneUiCard(
      child: AnimatedSize(
        duration: const Duration(milliseconds: 220),
        curve: Curves.easeOutCubic,
        alignment: Alignment.topCenter,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: (doc == null && _loadingDocName == null)
                  ? () => CanonBridge.pickDocument()
                  : null,
              child: Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          doc != null
                              ? summarizeFilename(doc.name, 26)
                              : 'Document',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            fontSize: 15,
                            fontWeight: FontWeight.w600,
                            color: OneUiColors.textPrimary,
                          ),
                        ),
                        Text(
                          doc != null
                              ? (_settings.nup != NUpMode.one
                                    ? '${doc.pageCount} p (${(doc.pageCount / _settings.nup.count).ceil()} sheets)'
                                    : '${doc.pageCount} page(s)')
                              : 'Supports PDF & photo(s) (2-in-1 / 4-in-1)',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            fontSize: 12,
                            color: OneUiColors.textMuted,
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (doc != null) ...[
                    IconButton(
                      onPressed: () {
                        CanonBridge.clearDocument();
                        setState(() {
                          _doc = null;
                          _previewPng = null;
                          _previewPage = 0;
                        });
                      },
                      icon: const AppIcon(
                        AppIconId.close,
                        size: 16,
                        color: OneUiColors.textSecondary,
                      ),
                      tooltip: 'Clear document',
                    ),
                    OneUiSolidButton(
                      label: 'Change',
                      icon: AppIconId.folder,
                      background: OneUiColors.blue,
                      foreground: OneUiColors.textPrimary,
                      onTap: () => CanonBridge.pickDocument(),
                    ),
                  ],
                ],
              ),
            ),
            if (_loadingDocName != null) ...[
              const SizedBox(height: 16),
              Center(
                child: Column(
                  children: [
                    AnimatedBuilder(
                      animation: _loadPulseAnim,
                      builder: (_, _) => MinimalPrinterLogo(
                        size: 56,
                        progress: 0.25 + 0.65 * _loadPulseAnim.value,
                      ),
                    ),
                    const SizedBox(height: 8),
                    Text(
                      'Loading ${summarizeFilename(_loadingDocName!, 22)}...',
                      style: const TextStyle(
                        fontSize: 12,
                        color: OneUiColors.textSecondary,
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 10),
            ] else if (_previewPng != null) ...[
              const SizedBox(height: 12),
              SizedBox(
                height: 328,
                child: GestureDetector(
                  onTap: _openFullscreenInspect,
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(18),
                    child: Container(
                      color: const Color(0xFF0B0B0D),
                      child: Stack(
                        children: [
                          Center(
                            child: Hero(
                              tag: 'sheet-preview',
                              child: RepaintBoundary(
                                child: AspectRatio(
                                  aspectRatio:
                                      1.0 / _settings.previewAspectRatio,
                                  child: Container(
                                    color: Colors.white,
                                    padding: const EdgeInsets.all(4),
                                    child: AnimatedSwitcher(
                                      duration: const Duration(
                                        milliseconds: 150,
                                      ),
                                      child: Image.memory(
                                        _previewPng!,
                                        key: ValueKey(_previewPage),
                                        fit: BoxFit.contain,
                                        filterQuality: FilterQuality.medium,
                                        gaplessPlayback: true,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                          Positioned(
                            right: 10,
                            bottom: 10,
                            child: Material(
                              color: Colors.black.withValues(alpha: 0.50),
                              borderRadius: BorderRadius.circular(14),
                              child: InkWell(
                                onTap: () {
                                  HapticFeedback.lightImpact();
                                  _openFullscreenInspect();
                                },
                                borderRadius: BorderRadius.circular(14),
                                splashColor: OneUiColors.blue.withValues(
                                  alpha: 0.30,
                                ),
                                highlightColor: OneUiColors.blue.withValues(
                                  alpha: 0.16,
                                ),
                                child: Container(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 11,
                                    vertical: 7,
                                  ),
                                  decoration: BoxDecoration(
                                    borderRadius: BorderRadius.circular(14),
                                    border: Border.all(
                                      color: Colors.white.withValues(
                                        alpha: 0.24,
                                      ),
                                      width: 1,
                                    ),
                                  ),
                                  child: const Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      AppIcon(
                                        AppIconId.zoomIn,
                                        size: 15,
                                        color: OneUiColors.textPrimary,
                                      ),
                                      SizedBox(width: 6),
                                      Text(
                                        'Zoom & Inspect',
                                        style: TextStyle(
                                          fontSize: 12,
                                          fontWeight: FontWeight.w600,
                                          color: OneUiColors.textPrimary,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              if (doc != null && doc.pageCount > 1) ...[
                const SizedBox(height: 10),
                Align(
                  alignment: Alignment.centerRight,
                  child: OneUiStepper(
                    leftLabel: '<',
                    leftIcon: AppIconId.chevronLeft,
                    leftEnabled: _previewPage > 0,
                    onLeft: () {
                      final next = (_previewPage - step).clamp(
                        0,
                        doc.pageCount - 1,
                      );
                      setState(() => _previewPage = next);
                      _renderSheet(next);
                    },
                    centerText: _pageStepperLabel(doc.pageCount),
                    centerWidth: step > 1 ? 68 : 54,
                    rightLabel: '>',
                    rightIcon: AppIconId.chevronRight,
                    rightEnabled: sheetEnd < doc.pageCount,
                    onRight: () {
                      final next = _previewPage + step;
                      if (next >= doc.pageCount) return;
                      setState(() => _previewPage = next);
                      _renderSheet(next);
                    },
                  ),
                ),
              ],
            ] else if (doc == null) ...[
              const SizedBox(height: 12),
              GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () => CanonBridge.pickDocument(),
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 14,
                    vertical: 18,
                  ),
                  decoration: BoxDecoration(
                    color: const Color(0xFF111216),
                    borderRadius: BorderRadius.circular(18),
                    border: Border.all(color: const Color(0xFF2A2C35)),
                  ),
                  child: Column(
                    children: [
                      Container(
                        width: 42,
                        height: 42,
                        decoration: BoxDecoration(
                          color: OneUiColors.blue.withValues(alpha: 0.14),
                          borderRadius: BorderRadius.circular(14),
                          border: Border.all(
                            color: OneUiColors.blue.withValues(alpha: 0.3),
                          ),
                        ),
                        child: const Center(
                          child: AppIcon(
                            AppIconId.folder,
                            size: 20,
                            color: OneUiColors.blue,
                          ),
                        ),
                      ),
                      const SizedBox(height: 8),
                      const Text(
                        'Tap to select PDF or photo(s)',
                        textAlign: TextAlign.center,
                        style: TextStyle(
                          fontSize: 12.5,
                          fontWeight: FontWeight.w500,
                          color: OneUiColors.textSecondary,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  void _selectTab(_SettingsTab tab) {
    if (tab == _activeTab) return;
    HapticFeedback.selectionClick();
    setState(() {
      _tabDir = tab.index > _activeTab.index ? 1 : -1;
      _activeTab = tab;
    });
  }

  Widget _buildSettingsCard(int docPages) {
    return OneUiCard(
      child: GestureDetector(
        behavior: HitTestBehavior.translucent,
        onHorizontalDragEnd: (details) {
          final vx = details.primaryVelocity ?? 0;
          if (vx < -280) {
            final next = _activeTab.index + 1;
            if (next < _SettingsTab.values.length) {
              _selectTab(_SettingsTab.values[next]);
            }
          } else if (vx > 280) {
            final prev = _activeTab.index - 1;
            if (prev >= 0) {
              _selectTab(_SettingsTab.values[prev]);
            }
          }
        },
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Container(
              padding: const EdgeInsets.all(4),
              decoration: BoxDecoration(
                color: const Color(0xFF0E0F13),
                borderRadius: BorderRadius.circular(16),
                border: Border.all(color: const Color(0xFF22242C)),
              ),
              child: LayoutBuilder(
                builder: (_, constraints) {
                  final tabW =
                      constraints.maxWidth / _SettingsTab.values.length;
                  return Stack(
                    children: [
                      AnimatedPositioned(
                        duration: const Duration(milliseconds: 220),
                        curve: Curves.easeOutCubic,
                        left: _activeTab.index * tabW,
                        top: 0,
                        bottom: 0,
                        width: tabW,
                        child: Container(
                          decoration: BoxDecoration(
                            gradient: const LinearGradient(
                              begin: Alignment.topCenter,
                              end: Alignment.bottomCenter,
                              colors: [Color(0xFF4FA3FF), Color(0xFF2878FF)],
                            ),
                            borderRadius: BorderRadius.circular(12),
                            border: Border.all(
                              color: Colors.white.withValues(alpha: 0.16),
                              width: 0.8,
                            ),
                            boxShadow: [
                              BoxShadow(
                                color: OneUiColors.blue.withValues(alpha: 0.28),
                                blurRadius: 8,
                                offset: const Offset(0, 2),
                              ),
                            ],
                          ),
                        ),
                      ),
                      Row(
                        children: [
                          _segTab('Quick', _SettingsTab.quick),
                          _segTab('Quality', _SettingsTab.quality),
                          _segTab('Range & Crop', _SettingsTab.rangeCrop),
                        ],
                      ),
                    ],
                  );
                },
              ),
            ),
            const SizedBox(height: 14),
            AnimatedSize(
              duration: const Duration(milliseconds: 200),
              curve: Curves.easeOutCubic,
              alignment: Alignment.topCenter,
              child: AnimatedSwitcher(
                duration: const Duration(milliseconds: 190),
                switchInCurve: Curves.easeOutCubic,
                switchOutCurve: Curves.easeInCubic,
                transitionBuilder: (child, anim) {
                  final isIncoming = child.key == ValueKey(_activeTab);
                  final offset = Offset(
                    (isIncoming ? 0.06 : -0.06) * _tabDir,
                    0,
                  );
                  return FadeTransition(
                    opacity: anim,
                    child: SlideTransition(
                      position: Tween<Offset>(
                        begin: offset,
                        end: Offset.zero,
                      ).animate(anim),
                      child: child,
                    ),
                  );
                },
                child: KeyedSubtree(
                  key: ValueKey(_activeTab),
                  child: switch (_activeTab) {
                    _SettingsTab.quick => _buildQuickTab(),
                    _SettingsTab.quality => _buildQualityTab(),
                    _SettingsTab.rangeCrop => _buildRangeTab(docPages),
                  },
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _segTab(String label, _SettingsTab tab) {
    final active = _activeTab == tab;
    return Expanded(
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => _selectTab(tab),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Center(
            child: AnimatedDefaultTextStyle(
              duration: const Duration(milliseconds: 180),
              curve: Curves.easeOutCubic,
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: active ? FontWeight.w600 : FontWeight.w500,
                color: active
                    ? OneUiColors.textPrimary
                    : OneUiColors.textSecondary,
              ),
              child: Text(label),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildQuickTab() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SectionLabel('Paper Size'),
        const SizedBox(height: 8),
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: PaperType.values.map((p) {
            return OneUiChip(
              label: p.label,
              active: _settings.paper == p,
              onTap: () => _updateSettings(_settings.copyWith(paper: p)),
            );
          }).toList(),
        ),
        if (_settings.model == PrinterModel.mf4120 &&
            _settings.paper == PaperType.envelope) ...[
          const SizedBox(height: 10),
          const SectionLabel('Envelope Size'),
          const SizedBox(height: 6),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: EnvelopeSize.values.map((e) {
              return OneUiChip(
                label: e.label,
                active: _settings.envelopeSize == e,
                onTap: () =>
                    _updateSettings(_settings.copyWith(envelopeSize: e)),
              );
            }).toList(),
          ),
        ],
        const SizedBox(height: 14),
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const SectionLabel('Resolution'),
                const SizedBox(height: 6),
                OneUiChip(label: '600 DPI Native', active: true, onTap: () {}),
              ],
            ),
            Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                const SectionLabel('Copies'),
                const SizedBox(height: 6),
                OneUiStepper(
                  leftLabel: '−',
                  leftIcon: AppIconId.minus,
                  leftEnabled: _settings.copies > 1,
                  onLeft: () => _updateSettings(
                    _settings.copyWith(copies: _settings.copies - 1),
                    persist: false,
                    reRender: false,
                  ),
                  centerText: '${_settings.copies}',
                  centerWidth: 42,
                  rightLabel: '+',
                  rightIcon: AppIconId.plus,
                  rightEnabled: _settings.copies < 99,
                  onRight: () => _updateSettings(
                    _settings.copyWith(copies: _settings.copies + 1),
                    persist: false,
                    reRender: false,
                  ),
                ),
              ],
            ),
          ],
        ),
        const SizedBox(height: 14),
        const SectionLabel('Two-Sided (Duplex)'),
        const SizedBox(height: 8),
        if (_settings.model == PrinterModel.mf4120 &&
            _settings.paper.supportsDuplex)
          Wrap(
            spacing: 6,
            children: DuplexMode.values.map((d) {
              return OneUiChip(
                label: d.label,
                active: _settings.duplex == d,
                onTap: () => _updateSettings(
                  _settings.copyWith(duplex: d, manualDuplex: false),
                  persist: false,
                  reRender: false,
                ),
              );
            }).toList(),
          )
        else
          Wrap(
            spacing: 6,
            children: [
              OneUiChip(
                label: 'Off',
                active: !_settings.manualDuplex,
                onTap: () => _updateSettings(
                  _settings.copyWith(manualDuplex: false),
                  persist: false,
                  reRender: false,
                ),
              ),
              OneUiChip(
                label: 'Manual 2-Sided',
                active: _settings.manualDuplex,
                onTap: () => _updateSettings(
                  _settings.copyWith(
                    manualDuplex: true,
                    duplex: DuplexMode.off,
                  ),
                  persist: false,
                  reRender: false,
                ),
              ),
            ],
          ),
      ],
    );
  }

  Widget _buildQualityTab() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SectionLabel('Render Mode'),
        const SizedBox(height: 8),
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: [
            ...PrintQuality.values.map((q) {
              return OneUiChip(
                label: q.label,
                active: _settings.quality == q,
                onTap: () => _updateSettings(_settings.copyWith(quality: q)),
              );
            }),
            if (_settings.model == PrinterModel.mf4120)
              OneUiChip(
                label: 'Toner Save',
                active: _settings.tonerSave,
                onTap: () => _updateSettings(
                  _settings.copyWith(tonerSave: !_settings.tonerSave),
                ),
              ),
          ],
        ),
        const SizedBox(height: 14),
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            SectionLabel('Toner Darkness  •  ${_settings.darkness}/9'),
            Row(
              children: [
                OneUiChip(
                  label: 'Lighter',
                  active: false,
                  onTap: () => _updateSettings(
                    _settings.copyWith(darkness: _settings.darkness - 1),
                  ),
                ),
                const SizedBox(width: 6),
                OneUiChip(
                  label: 'Darker',
                  active: false,
                  onTap: () => _updateSettings(
                    _settings.copyWith(darkness: _settings.darkness + 1),
                  ),
                ),
              ],
            ),
          ],
        ),
        const SizedBox(height: 8),
        DarknessMeter(
          darkness: _settings.darkness,
          onSelect: (level) =>
              _updateSettings(_settings.copyWith(darkness: level)),
        ),
        const SizedBox(height: 14),
        const SectionLabel('Scale • Orientation • Margins'),
        const SizedBox(height: 8),
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: [
            OneUiChip(
              label: 'Scale: ${_settings.scale.label}',
              active: _settings.scale != ScaleMode.fit,
              onTap: () => _updateSettings(
                _settings.copyWith(scale: _settings.scale.next()),
              ),
            ),
            OneUiChip(
              label: _settings.orientation.label,
              active: _settings.orientation != OrientationMode.auto,
              onTap: () => _updateSettings(
                _settings.copyWith(orientation: _settings.orientation.next()),
              ),
            ),
            OneUiChip(
              label:
                  (_settings.model == PrinterModel.mf4120 &&
                      _settings.margins == MarginMode.none)
                  ? 'Margin: Min safe'
                  : 'Margin: ${_settings.margins.label}',
              active: _settings.margins != MarginMode.normal,
              onTap: () => _updateSettings(
                _settings.copyWith(margins: _settings.margins.next()),
              ),
            ),
          ],
        ),
        const SizedBox(height: 14),
        const SectionLabel('Pages per Sheet (N-Up)'),
        const SizedBox(height: 8),
        Wrap(
          spacing: 6,
          children: NUpMode.values.map((n) {
            return OneUiChip(
              label: n.label,
              active: _settings.nup == n,
              onTap: () {
                final aligned = (_previewPage ~/ n.count) * n.count;
                _previewPage = aligned;
                _updateSettings(_settings.copyWith(nup: n));
              },
            );
          }).toList(),
        ),
      ],
    );
  }

  Widget _buildRangeTab(int docPages) {
    final normalizedRange = _settings.pageRange.trim().toLowerCase();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SectionLabel('Page Range (all, odd, even, 1-3, 5)'),
        const SizedBox(height: 8),
        TextField(
          controller: _rangeCtrl,
          onChanged: (val) async {
            final err = await CanonBridge.validatePageRange(val, docPages);
            if (!mounted) return;
            setState(() {
              _settings = _settings.copyWith(pageRange: val);
              _rangeError = err;
            });
          },
          style: const TextStyle(fontSize: 14, color: OneUiColors.textPrimary),
          decoration: InputDecoration(
            hintText: 'all, odd, even, or 1-3, 5',
            hintStyle: const TextStyle(color: OneUiColors.textMuted),
            filled: true,
            fillColor: const Color(0xFF0E0E11),
            contentPadding: const EdgeInsets.symmetric(
              horizontal: 12,
              vertical: 10,
            ),
            enabledBorder: OutlineInputBorder(
              borderRadius: BorderRadius.circular(14),
              borderSide: BorderSide(
                color: _rangeError != null
                    ? OneUiColors.red
                    : OneUiColors.cardBorder,
                width: 1.2,
              ),
            ),
            focusedBorder: OutlineInputBorder(
              borderRadius: BorderRadius.circular(14),
              borderSide: BorderSide(
                color: _rangeError != null ? OneUiColors.red : OneUiColors.blue,
                width: 1.4,
              ),
            ),
          ),
        ),
        if (_rangeError != null) ...[
          const SizedBox(height: 6),
          Text(
            _rangeError!,
            style: const TextStyle(fontSize: 11.5, color: OneUiColors.red),
          ),
        ],
        const SizedBox(height: 8),
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: [
            OneUiChip(
              label: 'All',
              active: normalizedRange == 'all',
              onTap: () => _setRangeText('all'),
            ),
            OneUiChip(
              label: 'Odd',
              active: normalizedRange == 'odd',
              onTap: () => _setRangeText('odd'),
            ),
            OneUiChip(
              label: 'Even',
              active: normalizedRange == 'even',
              onTap: () => _setRangeText('even'),
            ),
            OneUiChip(
              label: 'Page 1',
              active: normalizedRange == '1',
              onTap: () => _setRangeText('1'),
            ),
            OneUiChip(
              label: '1-3',
              active: normalizedRange == '1-3',
              onTap: () => _setRangeText('1-3'),
            ),
            OneUiChip(
              label: 'Order: ${_settings.pageOrder.label}',
              active: _settings.pageOrder == PageOrder.reverse,
              onTap: () {
                final next = _settings.pageOrder == PageOrder.forward
                    ? PageOrder.reverse
                    : PageOrder.forward;
                _updateSettings(
                  _settings.copyWith(pageOrder: next),
                  reRender: false,
                );
              },
            ),
          ],
        ),
        const SizedBox(height: 14),
        SectionLabel(
          'Crop Region (${(_settings.crop.left * 100).round()}%..${(_settings.crop.right * 100).round()}% × ${(_settings.crop.top * 100).round()}%..${(_settings.crop.bottom * 100).round()}%)',
        ),
        const SizedBox(height: 8),
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: CropPreset.values.map((c) {
            return OneUiChip(
              label: c.label,
              active: _settings.crop == c,
              onTap: () =>
                  _updateSettings(_settings.copyWith(crop: c), persist: false),
            );
          }).toList(),
        ),
      ],
    );
  }

  Widget _buildBottomBar(bool isPrinting, bool canPrint, Color statusCol) {
    final showProgress =
        isPrinting || _phase == _JobPhase.done || _phase == _JobPhase.failed;

    return Padding(
      padding: const EdgeInsets.fromLTRB(14, 2, 14, 6),
      child: Container(
        padding: const EdgeInsets.fromLTRB(14, 9, 14, 10),
        decoration: BoxDecoration(
          gradient: const LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [Color(0xFF171920), Color(0xFF101116)],
          ),
          borderRadius: BorderRadius.circular(22),
          border: Border.all(color: const Color(0xFF2C2E38)),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: 0.35),
              blurRadius: 14,
              offset: const Offset(0, -2),
            ),
          ],
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    '● $_statusMessage',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 11,
                      fontWeight: FontWeight.w500,
                      color: statusCol,
                    ),
                  ),
                ),
                if (isPrinting || _phase == _JobPhase.done) ...[
                  const SizedBox(width: 8),
                  Text(
                    '$_progressPct%',
                    style: TextStyle(
                      fontSize: 11,
                      fontWeight: FontWeight.bold,
                      color: statusCol,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ],
            ),
            if (showProgress) ...[
              const SizedBox(height: 5),
              RepaintBoundary(
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(4),
                  child: TweenAnimationBuilder<double>(
                    tween: Tween<double>(
                      begin: 0.0,
                      end: (_progressPct.clamp(0, 100)) / 100.0,
                    ),
                    duration: const Duration(milliseconds: 220),
                    curve: Curves.easeOutCubic,
                    builder: (_, val, _) => LinearProgressIndicator(
                      value: val,
                      minHeight: 4,
                      backgroundColor: OneUiColors.chipSurface,
                      valueColor: AlwaysStoppedAnimation<Color>(
                        _phase == _JobPhase.failed
                            ? OneUiColors.red
                            : (_phase == _JobPhase.done
                                  ? OneUiColors.green
                                  : OneUiColors.blue),
                      ),
                    ),
                  ),
                ),
              ),
            ],
            const SizedBox(height: 4),
            Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _settings.model.shortName,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w600,
                          color: OneUiColors.textPrimary,
                        ),
                      ),
                      Text(
                        _summaryText(),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontSize: 11,
                          color: OneUiColors.textSecondary,
                        ),
                      ),
                    ],
                  ),
                ),
                if (_phase == _JobPhase.failed &&
                    canPrint &&
                    _detectedDeviceId != null) ...[
                  OneUiSolidButton(
                    label: 'Retry',
                    icon: AppIconId.refresh,
                    background: OneUiColors.amber,
                    foreground: OneUiColors.bgBlack,
                    horizontalPadding: 14,
                    verticalPadding: 10,
                    radius: 18,
                    onTap: () => _startPrintJob(_detectedDeviceId!),
                  ),
                  const SizedBox(width: 6),
                ],
                OneUiSolidButton(
                  label: (isPrinting || _phase == _JobPhase.failed)
                      ? 'Cancel'
                      : 'Print',
                  icon: (isPrinting || _phase == _JobPhase.failed)
                      ? AppIconId.close
                      : AppIconId.printer,
                  elevated:
                      canPrint && !isPrinting && _phase != _JobPhase.failed,
                  background: (isPrinting || _phase == _JobPhase.failed)
                      ? OneUiColors.red
                      : (canPrint ? OneUiColors.blue : OneUiColors.chipSurface),
                  foreground:
                      (isPrinting || _phase == _JobPhase.failed || canPrint)
                      ? OneUiColors.textPrimary
                      : OneUiColors.textMuted,
                  horizontalPadding: 17,
                  verticalPadding: 10,
                  radius: 18,
                  onTap: () {
                    if (isPrinting) {
                      CanonBridge.cancelPrint();
                      setState(
                        () => _statusMessage = 'Cancelling print job...',
                      );
                    } else if (_phase == _JobPhase.failed) {
                      setState(() {
                        _phase = _JobPhase.idle;
                        _progressPct = 0;
                        _statusMessage = 'Print cancelled';
                      });
                    } else if (canPrint && _detectedDeviceId != null) {
                      _startPrintJob(_detectedDeviceId!);
                    } else {
                      setState(() {
                        _phase = _JobPhase.idle;
                        _statusMessage = _usbConnected
                            ? 'Grant USB printer permission first'
                            : 'Connect Canon printer via USB OTG first';
                      });
                    }
                  },
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
