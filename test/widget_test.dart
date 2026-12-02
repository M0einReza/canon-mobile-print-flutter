import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:canon_mobile_print_flutter/app.dart';
import 'package:canon_mobile_print_flutter/models/print_settings.dart';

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

    expect(expandPageRange1Based('all', 4), [1, 2, 3, 4]);
    expect(expandPageRange1Based('1-2, 4', 5), [1, 2, 4]);
    expect(expandPageRange1Based('odd', 5), [1, 3, 5]);
    expect(expandPageRange1Based('even', 1), isNull);
  });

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

  group('expandPageRange1Based edge cases', () {
    test('rejects malformed input instead of returning a partial list', () {
      // Empty range segments, reversed bounds, out-of-range and non-numeric
      // input must all fail closed (null) rather than silently printing
      // something the user did not ask for.
      expect(expandPageRange1Based('3-', 10), isNull);
      expect(expandPageRange1Based('5-2', 10), isNull);
      expect(expandPageRange1Based('abc', 10), isNull);
      expect(expandPageRange1Based('1,,3', 10), isNull);
      expect(expandPageRange1Based('1,', 10), isNull);
      expect(expandPageRange1Based('0', 10), isNull);
      expect(expandPageRange1Based('11', 10), isNull);
      expect(expandPageRange1Based('1-11', 10), isNull);
      expect(expandPageRange1Based('1-2-3', 10), isNull);
    });

    test('tolerates surrounding whitespace and mixed case', () {
      expect(expandPageRange1Based('  1 - 3 , 5 ', 6), [1, 2, 3, 5]);
      expect(expandPageRange1Based('ALL', 3), [1, 2, 3]);
      expect(expandPageRange1Based('Odd', 4), [1, 3]);
    });

    test('guards against a zero-page document', () {
      expect(expandPageRange1Based('all', 0), isNull);
      expect(expandPageRange1Based('1', 0), isNull);
    });
  });
}
