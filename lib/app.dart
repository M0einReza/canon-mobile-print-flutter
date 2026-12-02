import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'ui/home_page.dart';
import 'ui/widgets/oneui_components.dart';

class CanonMobilePrintApp extends StatelessWidget {
  const CanonMobilePrintApp({super.key});

  @override
  Widget build(BuildContext context) {
    SystemChrome.setSystemUIOverlayStyle(
      const SystemUiOverlayStyle(
        statusBarColor: Colors.transparent,
        statusBarIconBrightness: Brightness.light,
        systemNavigationBarColor: OneUiColors.bgBlack,
        systemNavigationBarIconBrightness: Brightness.light,
      ),
    );

    return MaterialApp(
      title: 'Canon Mobile Print',
      debugShowCheckedModeBanner: false,
      themeMode: ThemeMode.dark,
      darkTheme: ThemeData(
        brightness: Brightness.dark,
        scaffoldBackgroundColor: OneUiColors.bgBlack,
        splashFactory: InkRipple.splashFactory,
        colorScheme: const ColorScheme.dark(
          primary: OneUiColors.blue,
          surface: OneUiColors.cardSurface,
        ),
        useMaterial3: true,
      ),
      home: const CanonPrintHomePage(),
    );
  }
}
