import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:canon_mobile_print_flutter/app.dart';
import 'package:canon_mobile_print_flutter/models/print_settings.dart';
import 'package:canon_mobile_print_flutter/services/canon_bridge.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const bridgeChannel = MethodChannel('com.canon.mobileprint.flutter/bridge');

  setUp(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(bridgeChannel, (call) async {
          switch (call.method) {
            case 'loadPrefs':
              return '';
            case 'scanPrinters':
              return <Object?>[];
            case 'takePendingDocument':
              return null;
            case 'validatePageRange':
              final range = (call.arguments as Map)['range'] as String? ?? '';
              final maxPages = (call.arguments as Map)['maxPages'] as int? ?? 1;
              if (range.trim().toLowerCase() == 'even' && maxPages < 2) {
                return 'Document has only 1 page (no even pages)';
              }
              return null;
            case 'expandPageRange':
              final range = (call.arguments as Map)['range'] as String? ?? '';
              final maxPages = (call.arguments as Map)['maxPages'] as int? ?? 1;
              if (maxPages < 1) return null;
              final trimmed = range.trim().toLowerCase();
              if (trimmed == 'all') {
                return List<int>.generate(maxPages, (i) => i + 1);
              }
              if (trimmed == '1-2, 4' && maxPages >= 4) {
                return <int>[1, 2, 4];
              }
              return null;
            default:
              return null;
          }
        });
  });

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(bridgeChannel, null);
  });

  test('PrintSettings JSON roundtrip and duplex gating', () {
    const original = PrintSettings(
      model: PrinterModel.mf4120,
      paper: PaperType.letter,
      duplex: DuplexMode.longEdge,
      quality: PrintQuality.photo,
      darkness: 8,
      scale: ScaleMode.fill,
      orientation: OrientationMode.landscape,
      margins: MarginMode.narrow,
      nup: NUpMode.two,
      pageOrder: PageOrder.reverse,
    );
    final decoded = PrintSettings.fromPrefsJson(original.toPrefsJson());
    expect(decoded.model, PrinterModel.mf4120);
    expect(decoded.paper, PaperType.letter);
    expect(decoded.quality, PrintQuality.photo);
    expect(decoded.darkness, 8);
    expect(decoded.scale, ScaleMode.fill);
    expect(decoded.orientation, OrientationMode.landscape);
    expect(decoded.margins, MarginMode.narrow);
    expect(decoded.nup, NUpMode.two);
    expect(decoded.pageOrder, PageOrder.reverse);

    final a5 = original.copyWith(paper: PaperType.a5);
    expect(a5.effectiveDuplex, DuplexMode.off);

    final lbp = original.copyWith(model: PrinterModel.lbp1120);
    expect(lbp.effectiveDuplex, DuplexMode.off);

    final manual = lbp.copyWith(manualDuplex: true);
    expect(manual.manualDuplex, isTrue);
    expect(manual.effectiveDuplex, DuplexMode.off);
  });

  test(
    'CanonBridge page range calls forward arguments to native bridge',
    () async {
      expect(
        await CanonBridge.validatePageRange('even', 1),
        'Document has only 1 page (no even pages)',
      );
      expect(await CanonBridge.validatePageRange('all', 4), isNull);
      expect(await CanonBridge.expandPageRange('all', 4), [1, 2, 3, 4]);
      expect(await CanonBridge.expandPageRange('1-2, 4', 5), [1, 2, 4]);
      expect(await CanonBridge.expandPageRange('invalid', 5), isNull);
    },
  );

  test('summarizeFilename preserves extension cleanly', () {
    expect(summarizeFilename('short.pdf', 22), 'short.pdf');
    final s = summarizeFilename(
      'very_long_contract_document_final_approved.pdf',
      22,
    );
    expect(s.endsWith('.pdf'), isTrue);
    expect(s.length <= 22, isTrue);
  });

  testWidgets('Home UI displays One UI cards, N-Up and Odd/Even options', (
    tester,
  ) async {
    await tester.pumpWidget(const CanonMobilePrintApp());
    await tester.pump(const Duration(milliseconds: 900));

    expect(find.text('Canon Mobile Print'), findsOneWidget);
    expect(find.text('Scan USB OTG'), findsOneWidget);
    expect(find.text('Tap to select PDF or photo(s)'), findsOneWidget);
    expect(find.text('Manual 2-Sided'), findsOneWidget);

    await tester.tap(find.text('Quality'));
    await tester.pump();
    expect(find.text('1-in-1'), findsOneWidget);
    expect(find.text('2-in-1'), findsOneWidget);
    expect(find.text('4-in-1'), findsOneWidget);

    await tester.tap(find.text('Range & Crop'));
    await tester.pump();
    expect(find.text('Odd'), findsOneWidget);
    expect(find.text('Even'), findsOneWidget);
  });
}
