import 'package:dateapp/features/couple/couple_page.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  testWidgets('album shows server-provided partner and days, including zero', (
    tester,
  ) async {
    FlutterSecureStorage.setMockInitialValues({});
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          coupleProvider.overrideWith(
            (_) async => {
              'partner': {'display_name': 'Test Partner'},
              'started_on': '2026-01-01',
              'days_together': 0,
            },
          ),
        ],
        child: const MaterialApp(home: CouplePage()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Test Partner'), findsOneWidget);
    expect(find.text('0 days together'), findsOneWidget);
    expect(find.text('Edit your anniversary'), findsOneWidget);
    expect(find.text('Generate invitation'), findsNothing);
  });
}
