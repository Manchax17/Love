import 'package:material_ui/material_ui.dart';

abstract final class AlbumStyle {
  static const gap = 16.0;
  static const frame = 24.0;
  static const radius = 24.0;

  static ThemeData theme(Brightness brightness) {
    final dark = brightness == Brightness.dark;
    const clay = Color(0xFF97463D);
    final palette =
        ColorScheme.fromSeed(seedColor: clay, brightness: brightness).copyWith(
          primary: dark ? const Color(0xFFF3ABA1) : clay,
          onPrimary: dark ? const Color(0xFF52251F) : Colors.white,
          surface: dark ? const Color(0xFF20191F) : const Color(0xFFFFF7EF),
          surfaceContainer: dark
              ? const Color(0xFF2D222B)
              : const Color(0xFFFFFDFB),
          onSurface: dark ? const Color(0xFFF8EAE7) : const Color(0xFF302329),
          onSurfaceVariant: dark
              ? const Color(0xFFE1C8D2)
              : const Color(0xFF6F515A),
          secondaryContainer: dark
              ? const Color(0xFF46344E)
              : const Color(0xFFEBE0F4),
          onSecondaryContainer: dark
              ? const Color(0xFFF1DBFA)
              : const Color(0xFF4D395C),
        );
    final base = ThemeData(colorScheme: palette);
    return base.copyWith(
      scaffoldBackgroundColor: palette.surface,
      textTheme: base.textTheme.copyWith(
        displaySmall: base.textTheme.displaySmall?.copyWith(
          fontFamily: 'serif',
        ),
        headlineMedium: base.textTheme.headlineMedium?.copyWith(
          fontFamily: 'serif',
        ),
      ),
      inputDecorationTheme: InputDecorationThemeData(
        filled: true,
        fillColor: palette.surfaceContainer,
        border: OutlineInputBorder(borderRadius: BorderRadius.circular(16)),
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(minimumSize: const Size(48, 48)),
      ),
    );
  }
}
