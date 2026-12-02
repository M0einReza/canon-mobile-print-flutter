import 'dart:convert';

enum PrinterModel {
  lbp1120(0, 'LBP-1120', 'CAPT v1.5'),
  mf4120(1, 'MF4120', 'UFR II LT • Duplex');

  const PrinterModel(this.nativeIdx, this.shortName, this.subtitle);
  final int nativeIdx;
  final String shortName;
  final String subtitle;

  static PrinterModel fromIdx(int idx) =>
      idx == 1 ? PrinterModel.mf4120 : PrinterModel.lbp1120;
}

enum PaperType {
  a4(0, 'A4', true, 7016 / 4992, 6968 / 4736),
  letter(1, 'Letter', true, 6600 / 5120, 6600 / 4896),
  legal(2, 'Legal', true, 8400 / 5120, 8400 / 4896),
  executive(3, 'Executive', false, 6300 / 4352, 6300 / 4176),
  b5(4, 'B5', false, 6071 / 4320, 6070 / 4128),
  a5(5, 'A5', false, 4961 / 3520, 4960 / 3360),
  envelope(6, 'Envelope', false, 5200 / 3000, 5200 / 2496);

  const PaperType(
    this.nativeIdx,
    this.label,
    this.supportsDuplex,
    this.mfAspect,
    this.lbpAspect,
  );

  final int nativeIdx;
  final String label;
  final bool supportsDuplex;
  final double mfAspect;
  final double lbpAspect;

  double aspectRatioFor(PrinterModel m) =>
      m == PrinterModel.mf4120 ? mfAspect : lbpAspect;

  static PaperType fromIdx(int idx) => PaperType.values.firstWhere(
        (p) => p.nativeIdx == idx,
        orElse: () => PaperType.a4,
      );
}

enum DuplexMode {
  off(0, 'Off'),
  longEdge(1, 'Long Edge'),
  shortEdge(2, 'Short Edge');

  const DuplexMode(this.nativeIdx, this.label);
  final int nativeIdx;
  final String label;
}

enum ScaleMode {
  fit(0, 'Fit'),
  fill(1, 'Fill'),
  actual(2, 'Actual');

  const ScaleMode(this.nativeIdx, this.label);
  final int nativeIdx;
  final String label;

  ScaleMode next() => ScaleMode.values[(index + 1) % ScaleMode.values.length];

  static ScaleMode fromIdx(int idx) => ScaleMode.values.firstWhere(
        (s) => s.nativeIdx == idx,
        orElse: () => ScaleMode.fit,
      );
}

enum OrientationMode {
  auto(0, 'Auto'),
  portrait(1, 'Portrait'),
  landscape(2, 'Landscape');

  const OrientationMode(this.nativeIdx, this.label);
  final int nativeIdx;
  final String label;

  OrientationMode next() =>
      OrientationMode.values[(index + 1) % OrientationMode.values.length];

  static OrientationMode fromIdx(int idx) => OrientationMode.values.firstWhere(
        (o) => o.nativeIdx == idx,
        orElse: () => OrientationMode.auto,
      );
}

enum MarginMode {
  normal(0, 'Normal'),
  narrow(1, 'Narrow'),
  none(2, 'None');

  const MarginMode(this.nativeIdx, this.label);
  final int nativeIdx;
  final String label;

  MarginMode next() => MarginMode.values[(index + 1) % MarginMode.values.length];

  static MarginMode fromIdx(int idx) => MarginMode.values.firstWhere(
        (m) => m.nativeIdx == idx,
        orElse: () => MarginMode.normal,
      );
}

enum PrintQuality {
  textClean(0, 'Text Clean'),
  graphics(1, 'Graphics'),
  photo(2, 'Photo');

  const PrintQuality(this.nativeIdx, this.label);
  final int nativeIdx;
  final String label;

  static PrintQuality fromIdx(int idx) => PrintQuality.values.firstWhere(
        (q) => q.nativeIdx == idx,
        orElse: () => PrintQuality.textClean,
      );
}

enum PageOrder {
  forward(0, 'Forward'),
  reverse(1, 'Reverse');

  const PageOrder(this.nativeIdx, this.label);
  final int nativeIdx;
  final String label;

  static PageOrder fromIdx(int idx) =>
      idx == 1 ? PageOrder.reverse : PageOrder.forward;
}

enum NUpMode {
  one(1, '1-in-1'),
  two(2, '2-in-1'),
  four(4, '4-in-1');

  const NUpMode(this.count, this.label);
  final int count;
  final String label;

  static NUpMode fromCount(int count) => NUpMode.values.firstWhere(
        (n) => n.count == count,
        orElse: () => NUpMode.one,
      );
}

enum CropPreset {
  full('Full', 0.0, 0.0, 1.0, 1.0),
  center80('Center 80%', 0.1, 0.1, 0.9, 0.9),
  topHalf('Top Half', 0.0, 0.0, 1.0, 0.5),
  botHalf('Bot Half', 0.0, 0.5, 1.0, 1.0);

  const CropPreset(this.label, this.left, this.top, this.right, this.bottom);
  final String label;
  final double left;
  final double top;
  final double right;
  final double bottom;

  bool get isFull => this == CropPreset.full;
}

class PrintSettings {
  const PrintSettings({
    this.model = PrinterModel.lbp1120,
    this.paper = PaperType.a4,
    this.duplex = DuplexMode.off,
    this.manualDuplex = false,
    this.copies = 1,
    this.pageRange = 'all',
    this.pageOrder = PageOrder.forward,
    this.scale = ScaleMode.fit,
    this.orientation = OrientationMode.auto,
    this.margins = MarginMode.normal,
    this.quality = PrintQuality.textClean,
    this.darkness = 5,
    this.nup = NUpMode.one,
    this.crop = CropPreset.full,
  });

  final PrinterModel model;
  final PaperType paper;
  final DuplexMode duplex;
  final bool manualDuplex;
  final int copies;
  final String pageRange;
  final PageOrder pageOrder;
  final ScaleMode scale;
  final OrientationMode orientation;
  final MarginMode margins;
  final PrintQuality quality;
  final int darkness;
  final NUpMode nup;
  final CropPreset crop;

  DuplexMode get effectiveDuplex =>
      (model == PrinterModel.mf4120 && paper.supportsDuplex && !manualDuplex)
          ? duplex
          : DuplexMode.off;

  PrintSettings copyWith({
    PrinterModel? model,
    PaperType? paper,
    DuplexMode? duplex,
    bool? manualDuplex,
    int? copies,
    String? pageRange,
    PageOrder? pageOrder,
    ScaleMode? scale,
    OrientationMode? orientation,
    MarginMode? margins,
    PrintQuality? quality,
    int? darkness,
    NUpMode? nup,
    CropPreset? crop,
  }) {
    final nextModel = model ?? this.model;
    final nextPaper = paper ?? this.paper;
    final supportsAutoDuplex =
        nextModel == PrinterModel.mf4120 && nextPaper.supportsDuplex;
    var nextDuplex = duplex ?? this.duplex;
    var nextManual = manualDuplex ?? this.manualDuplex;
    if (!supportsAutoDuplex) {
      nextDuplex = DuplexMode.off;
    } else if (nextDuplex != DuplexMode.off ||
        (manualDuplex == null && model != null)) {
      nextManual = false;
    }
    return PrintSettings(
      model: nextModel,
      paper: nextPaper,
      duplex: nextDuplex,
      manualDuplex: nextManual,
      copies: (copies ?? this.copies).clamp(1, 99),
      pageRange: pageRange ?? this.pageRange,
      pageOrder: pageOrder ?? this.pageOrder,
      scale: scale ?? this.scale,
      orientation: orientation ?? this.orientation,
      margins: margins ?? this.margins,
      quality: quality ?? this.quality,
      darkness: (darkness ?? this.darkness).clamp(1, 9),
      nup: nup ?? this.nup,
      crop: crop ?? this.crop,
    );
  }

  String toPrefsJson() => jsonEncode({
        'model': model.nativeIdx,
        'paper': paper.nativeIdx,
        'quality': quality.nativeIdx,
        'darkness': darkness,
        'scale': scale.nativeIdx,
        'orientation': orientation.nativeIdx,
        'margins': margins.nativeIdx,
        'nup': nup.count,
        'pageOrder': pageOrder.nativeIdx,
      });

  factory PrintSettings.fromPrefsJson(String raw) {
    if (raw.trim().isEmpty) return const PrintSettings();
    try {
      final map = jsonDecode(raw) as Map<String, dynamic>;
      return PrintSettings(
        model: PrinterModel.fromIdx((map['model'] as num?)?.toInt() ?? 0),
        paper: PaperType.fromIdx((map['paper'] as num?)?.toInt() ?? 0),
        quality: PrintQuality.fromIdx((map['quality'] as num?)?.toInt() ?? 0),
        darkness: ((map['darkness'] as num?)?.toInt() ?? 5).clamp(1, 9),
        scale: ScaleMode.fromIdx((map['scale'] as num?)?.toInt() ?? 0),
        orientation:
            OrientationMode.fromIdx((map['orientation'] as num?)?.toInt() ?? 0),
        margins: MarginMode.fromIdx((map['margins'] as num?)?.toInt() ?? 0),
        nup: NUpMode.fromCount((map['nup'] as num?)?.toInt() ?? 1),
        pageOrder:
            PageOrder.fromIdx((map['pageOrder'] as num?)?.toInt() ?? 0),
      );
    } catch (_) {
      return const PrintSettings();
    }
  }
}

class UsbPrinterInfo {
  const UsbPrinterInfo({
    required this.deviceId,
    required this.vendorId,
    required this.productId,
    required this.model,
    required this.hasPermission,
    required this.deviceName,
  });

  final int deviceId;
  final int vendorId;
  final int productId;
  final PrinterModel model;
  final bool hasPermission;
  final String deviceName;

  factory UsbPrinterInfo.fromMap(Map<Object?, Object?> m) {
    return UsbPrinterInfo(
      deviceId: (m['deviceId'] as num?)?.toInt() ?? 0,
      vendorId: (m['vendorId'] as num?)?.toInt() ?? 0,
      productId: (m['productId'] as num?)?.toInt() ?? 0,
      model: PrinterModel.fromIdx((m['modelIdx'] as num?)?.toInt() ?? 0),
      hasPermission: (m['hasPermission'] as bool?) ?? false,
      deviceName: (m['deviceName'] as String?) ?? 'Canon USB Printer',
    );
  }
}

class LoadedDocumentInfo {
  const LoadedDocumentInfo({
    required this.name,
    required this.pageCount,
  });

  final String name;
  final int pageCount;
}

List<int>? expandPageRange1Based(String range, int maxPages) {
  if (maxPages < 1) return null;
  final r = range.trim().toLowerCase();
  if (r.isEmpty || r == 'all') {
    return List<int>.generate(maxPages, (i) => i + 1);
  }
  if (r == 'odd') {
    return [for (int i = 1; i <= maxPages; i += 2) i];
  }
  if (r == 'even') {
    if (maxPages < 2) return null;
    return [for (int i = 2; i <= maxPages; i += 2) i];
  }
  final out = <int>[];
  for (final rawPart in r.split(',')) {
    final part = rawPart.trim();
    if (part.isEmpty) return null;
    if (part.contains('-')) {
      final bounds = part.split('-');
      if (bounds.length != 2) return null;
      final s = int.tryParse(bounds[0].trim());
      final e = int.tryParse(bounds[1].trim());
      if (s == null || e == null || s < 1 || e > maxPages || s > e) {
        return null;
      }
      for (int p = s; p <= e; p++) {
        out.add(p);
      }
    } else {
      final p = int.tryParse(part);
      if (p == null || p < 1 || p > maxPages) return null;
      out.add(p);
    }
  }
  return out.isEmpty ? null : out;
}

String summarizeFilename(String name, int maxChars) {
  final trimmed = name.trim();
  if (maxChars < 8 || trimmed.length <= maxChars) return trimmed;
  final dot = trimmed.lastIndexOf('.');
  if (dot > 0 && dot < trimmed.length - 1) {
    final stem = trimmed.substring(0, dot);
    final ext = trimmed.substring(dot + 1);
    final reserved = 1 + ext.length + 3;
    if (ext.length <= 8 && maxChars > reserved + 3) {
      final budget = maxChars - reserved;
      final tailLen = (budget ~/ 3).clamp(2, 4);
      final headLen = (budget - tailLen).clamp(2, stem.length);
      if (stem.length > headLen + tailLen) {
        return '${stem.substring(0, headLen)}...${stem.substring(stem.length - tailLen)}.$ext';
      }
    }
  }
  final tailLen = (maxChars ~/ 3).clamp(3, 6);
  final headLen = (maxChars - tailLen - 3).clamp(2, trimmed.length);
  return '${trimmed.substring(0, headLen)}...${trimmed.substring(trimmed.length - tailLen)}';
}
