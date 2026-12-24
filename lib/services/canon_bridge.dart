import 'dart:async';

import 'package:flutter/services.dart';

import '../models/print_settings.dart';

sealed class CanonBridgeEvent {}

class UsbChangedEvent extends CanonBridgeEvent {}

class DocumentLoadingEvent extends CanonBridgeEvent {
  DocumentLoadingEvent(this.name);
  final String name;
}

class DocumentOpenedEvent extends CanonBridgeEvent {
  DocumentOpenedEvent({this.doc, this.error});
  final LoadedDocumentInfo? doc;
  final String? error;
}

class PrintProgressEvent extends CanonBridgeEvent {
  PrintProgressEvent(this.pct, this.message);
  final int pct;
  final String message;
}

/// A non-fatal native failure that was recovered from but is worth surfacing.
class RecoverableErrorEvent extends CanonBridgeEvent {
  RecoverableErrorEvent(this.where, this.message);
  final String where;
  final String message;
}

class CanonBridge {
  CanonBridge._();

  static const _method = MethodChannel('com.canon.mobileprint.flutter/bridge');
  static const _events = EventChannel('com.canon.mobileprint.flutter/events');

  static const _maxPendingEvents = 32;
  static Stream<CanonBridgeEvent>? _eventStream;

  /// Buffered events emitted while no listener was attached, plus the most recent
  /// USB-state event so late subscribers still see an already-attached device.
  static final List<CanonBridgeEvent> _pendingEvents = [];
  static UsbChangedEvent? _lastUsbChanged;

  static CanonBridgeEvent? _parseEvent(Object? raw) {
    if (raw is! Map) return null;
    switch (raw['type']) {
      case 'usbChanged':
        return UsbChangedEvent();
      case 'docLoading':
        return DocumentLoadingEvent((raw['name'] as String?) ?? 'document');
      case 'docOpened':
        final err = raw['error'] as String?;
        if (err != null && err.isNotEmpty) {
          return DocumentOpenedEvent(error: err);
        }
        return DocumentOpenedEvent(
          doc: LoadedDocumentInfo(
            name: (raw['name'] as String?) ?? 'document',
            pageCount: (raw['pageCount'] as num?)?.toInt() ?? 1,
          ),
        );
      case 'printProgress':
        return PrintProgressEvent(
          (raw['pct'] as num?)?.toInt() ?? 0,
          (raw['message'] as String?) ?? '',
        );
      case 'recoverableError':
        return RecoverableErrorEvent(
          (raw['where'] as String?) ?? 'native',
          (raw['message'] as String?) ?? 'unknown error',
        );
      default:
        return null;
    }
  }

  static Stream<CanonBridgeEvent> get events {
    final existing = _eventStream;
    if (existing != null) return existing;

    late final StreamController<CanonBridgeEvent> controller;
    StreamSubscription<dynamic>? subscription;

    controller = StreamController<CanonBridgeEvent>.broadcast(
      onListen: () {
        // Attach to the platform channel and replay any buffered events (plus
        // sticky USB state if not already queued) so no early event is dropped.
        final hadUsbInQueue = _pendingEvents.any((e) => e is UsbChangedEvent);
        if (_pendingEvents.isNotEmpty) {
          for (final queued in _pendingEvents) {
            controller.add(queued);
          }
          _pendingEvents.clear();
        }
        final last = _lastUsbChanged;
        if (!hadUsbInQueue && last != null) {
          controller.add(last);
        }
        subscription ??= _events.receiveBroadcastStream().listen((raw) {
          final event = _parseEvent(raw);
          if (event == null) return;
          if (event is UsbChangedEvent) _lastUsbChanged = event;
          if (controller.hasListener) {
            controller.add(event);
          } else {
            if (event is UsbChangedEvent) {
              _pendingEvents.removeWhere((e) => e is UsbChangedEvent);
            }
            if (_pendingEvents.length >= _maxPendingEvents) {
              _pendingEvents.removeAt(0);
            }
            _pendingEvents.add(event);
          }
        });
      },
      onCancel: () {
        final current = subscription;
        subscription = null;
        current?.cancel();
      },
    );

    _eventStream = controller.stream;
    return controller.stream;
  }

  static Future<List<UsbPrinterInfo>> scanPrinters() async {
    final res = await _method.invokeMethod<List<Object?>>('scanPrinters');
    if (res == null) return const [];
    return res
        .whereType<Map<Object?, Object?>>()
        .map(UsbPrinterInfo.fromMap)
        .toList();
  }

  static Future<bool> requestPermission(int deviceId) async {
    final res = await _method.invokeMethod<bool>('requestPermission', {
      'deviceId': deviceId,
    });
    return res ?? false;
  }

  static Future<(bool, String)> checkPrinterStatus(
    int deviceId,
    PrinterModel model,
  ) async {
    final res = await _method.invokeMethod<Map<Object?, Object?>>(
      'checkPrinterStatus',
      {'deviceId': deviceId, 'modelIdx': model.nativeIdx},
    );
    if (res == null) return (false, 'Status unavailable');
    final ok = (res['ok'] as bool?) ?? false;
    final msg = (res['message'] as String?) ?? 'Unknown status';
    return (ok, msg);
  }

  static Future<void> pickDocument() async {
    await _method.invokeMethod<void>('pickDocument');
  }

  static Future<LoadedDocumentInfo?> takePendingDocument() async {
    final res = await _method.invokeMethod<Map<Object?, Object?>>(
      'takePendingDocument',
    );
    if (res == null) return null;
    final err = res['error'] as String?;
    if (err != null && err.isNotEmpty) {
      throw Exception(err);
    }
    final name = res['name'] as String?;
    final count = (res['pageCount'] as num?)?.toInt();
    if (name == null || count == null) return null;
    return LoadedDocumentInfo(name: name, pageCount: count);
  }

  static Future<void> clearDocument() async {
    await _method.invokeMethod<void>('clearDocument');
  }

  static Future<String?> validatePageRange(String range, int maxPages) async {
    return _method.invokeMethod<String>('validatePageRange', {
      'range': range,
      'maxPages': maxPages,
    });
  }

  static Future<List<int>?> expandPageRange(String range, int maxPages) async {
    final res = await _method.invokeMethod<List<Object?>>('expandPageRange', {
      'range': range,
      'maxPages': maxPages,
    });
    if (res == null) return null;
    return res.whereType<num>().map((n) => n.toInt()).toList();
  }

  static Future<Uint8List?> renderPreviewPng({
    required int sheetStartPage,
    required PrintSettings settings,
    required bool useLoadedDoc,
    required int seq,
  }) async {
    return _method.invokeMethod<Uint8List>('renderPreview', {
      'seq': seq,
      'sheetStartPage': sheetStartPage,
      'modelIdx': settings.model.nativeIdx,
      'paperIdx': settings.paper.nativeIdx,
      'scaleIdx': settings.scale.nativeIdx,
      'orientIdx': settings.orientation.nativeIdx,
      'marginIdx': settings.margins.nativeIdx,
      'qualityIdx': settings.quality.nativeIdx,
      'darkness': settings.darkness,
      'envelopeSizeIdx': settings.envelopeSize.nativeIdx,
      'tonerSave': settings.effectiveTonerSave,
      'nupCount': settings.nup.count,
      'cropL': settings.crop.left,
      'cropT': settings.crop.top,
      'cropR': settings.crop.right,
      'cropB': settings.crop.bottom,
      'useLoadedDoc': useLoadedDoc,
    });
  }

  static Future<String> startPrintJob({
    required int deviceId,
    required PrintSettings settings,
    required bool useLoadedDoc,
  }) async {
    final msg = await _method.invokeMethod<String>('startPrintJob', {
      'deviceId': deviceId,
      'copies': settings.copies,
      'rangeStr': settings.pageRange,
      'pageOrderIdx': settings.pageOrder.nativeIdx,
      'duplexIdx': settings.effectiveDuplex.nativeIdx,
      'modelIdx': settings.model.nativeIdx,
      'paperIdx': settings.paper.nativeIdx,
      'scaleIdx': settings.scale.nativeIdx,
      'orientIdx': settings.orientation.nativeIdx,
      'marginIdx': settings.margins.nativeIdx,
      'qualityIdx': settings.quality.nativeIdx,
      'darkness': settings.darkness,
      'envelopeSizeIdx': settings.envelopeSize.nativeIdx,
      'tonerSave': settings.effectiveTonerSave,
      'nupCount': settings.nup.count,
      'cropL': settings.crop.left,
      'cropT': settings.crop.top,
      'cropR': settings.crop.right,
      'cropB': settings.crop.bottom,
      'useLoadedDoc': useLoadedDoc,
    });
    return msg ?? 'Print completed';
  }

  static Future<void> cancelPrint() async {
    await _method.invokeMethod<void>('cancelPrint');
  }

  static Future<String> getPrintLogs() async {
    final res = await _method.invokeMethod<String>('getPrintLogs');
    return res ?? '';
  }

  static Future<void> clearPrintLogs() async {
    await _method.invokeMethod<void>('clearPrintLogs');
  }

  static Future<PrintSettings> loadPrefs() async {
    final raw = await _method.invokeMethod<String>('loadPrefs');
    return PrintSettings.fromPrefsJson(raw ?? '');
  }

  static Future<void> savePrefs(PrintSettings settings) async {
    await _method.invokeMethod<void>('savePrefs', {
      'json': settings.toPrefsJson(),
    });
  }
}
