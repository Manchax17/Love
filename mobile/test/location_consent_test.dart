import 'package:dateapp/features/location/location_state.dart';
import 'package:dateapp/features/location/map_page.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  testWidgets('privacy starts off and explains foreground sharing', (
    tester,
  ) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          locationProvider.overrideWith(
            (_) async => LocationState({
              'enabled': false,
              'partner_enabled': false,
              'own': null,
              'partner': null,
              'distance_m': null,
            }),
          ),
        ],
        child: const MaterialApp(home: PrivacyPage()),
      ),
    );
    await tester.pumpAndSettle();
    final control = find.byType(SwitchListTile);
    expect(tester.widget<SwitchListTile>(control).value, isFalse);
    expect(
      find.text('Only in the foreground. Your last fix expires.'),
      findsOneWidget,
    );
  });
}
