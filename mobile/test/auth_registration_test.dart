import 'package:dateapp/core/date_api.dart';
import 'package:dateapp/core/session.dart';
import 'package:dateapp/features/auth/auth_pages.dart';
import 'package:dio/dio.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

Finder field(String label) => find.widgetWithText(TextFormField, label);

Future<void> registration(WidgetTester tester) async {
  tester.view.physicalSize = const Size(560, 1100);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    const ProviderScope(child: MaterialApp(home: AuthPage(registration: true))),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('an invalid password explains its minimum before network I/O', (
    tester,
  ) async {
    await registration(tester);
    await tester.enterText(field('Display name'), 'Test Partner');
    await tester.enterText(field('Email'), 'partner@example.test');
    await tester.enterText(field('Password'), 'short');
    await tester.tap(find.widgetWithText(FilledButton, 'Create account'));
    await tester.pumpAndSettle();
    expect(find.text('Enter a valid password.'), findsNothing);
    expect(find.text('Use at least 15 characters.'), findsOneWidget);
  });

  testWidgets(
    'requirements update while typing and password visibility can be toggled',
    (tester) async {
      final semantics = tester.ensureSemantics();
      try {
        await registration(tester);
        expect(
          find.bySemanticsLabel('At least 15 characters: pending'),
          findsOneWidget,
        );
        expect(
          find.bySemanticsLabel('At most 128 characters: pending'),
          findsOneWidget,
        );
        await tester.enterText(field('Password'), 'casa mar y aire');
        await tester.pump();
        expect(
          find.bySemanticsLabel('At least 15 characters: met'),
          findsOneWidget,
        );
        expect(
          find.bySemanticsLabel('At most 128 characters: met'),
          findsOneWidget,
        );
        await tester.enterText(field('Password'), '🌙' * 129);
        await tester.pump();
        expect(
          find.bySemanticsLabel('At most 128 characters: pending'),
          findsOneWidget,
        );
        expect(
          tester
              .widget<EditableText>(
                find.descendant(
                  of: field('Password'),
                  matching: find.byType(EditableText),
                ),
              )
              .obscureText,
          isTrue,
        );
        await tester.tap(find.byTooltip('Show password'));
        await tester.pump();
        expect(
          tester
              .widget<EditableText>(
                find.descendant(
                  of: field('Password'),
                  matching: find.byType(EditableText),
                ),
              )
              .obscureText,
          isFalse,
        );
        expect(find.byTooltip('Hide password'), findsOneWidget);
      } finally {
        semantics.dispose();
      }
    },
  );

  testWidgets('a mismatch is specific and does not move the submit action', (
    tester,
  ) async {
    await registration(tester);
    await tester.enterText(field('Password'), 'casa mar y aire');
    final submit = find.widgetWithText(FilledButton, 'Create account');
    final origin = tester.getTopLeft(submit);
    await tester.enterText(field('Confirm password'), 'otra frase distinta');
    await tester.pumpAndSettle();
    expect(find.text('Passwords do not match.'), findsOneWidget);
    expect(tester.getTopLeft(submit), origin);
    await tester.enterText(field('Confirm password'), 'casa mar y aire');
    await tester.pumpAndSettle();
    expect(find.text('Passwords do not match.'), findsNothing);
  });

  testWidgets(
    'submit sends exact confirmation and redirects without automatic sign-in',
    (tester) async {
      tester.view.physicalSize = const Size(560, 1100);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final calls = <RequestOptions>[];
      final client = Dio(BaseOptions(baseUrl: 'https://example.test'));
      client.interceptors.add(
        InterceptorsWrapper(
          onRequest: (request, handler) {
            calls.add(request);
            handler.resolve(
              Response<void>(requestOptions: request, statusCode: 204),
            );
          },
        ),
      );
      final router = GoRouter(
        initialLocation: '/register',
        routes: [
          GoRoute(
            path: '/register',
            builder: (_, _) => const AuthPage(registration: true),
          ),
          GoRoute(
            path: '/login',
            builder: (_, _) => const AuthPage(registration: false),
          ),
        ],
      );
      addTearDown(router.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            apiProvider.overrideWithValue(
              DateApi(const FlutterSecureStorage(), client: client),
            ),
          ],
          child: MaterialApp.router(routerConfig: router),
        ),
      );
      await tester.pumpAndSettle();
      await tester.enterText(field('Display name'), 'Test Partner');
      await tester.enterText(field('Email'), 'partner@example.test');
      const password = ' casa mar y aire ';
      await tester.enterText(field('Password'), password);
      await tester.enterText(field('Confirm password'), password);
      await tester.tap(find.widgetWithText(FilledButton, 'Create account'));
      await tester.pumpAndSettle();
      expect(calls.single.path, '/v1/auth/register');
      expect(calls.single.data, {
        'email': 'partner@example.test',
        'password': password,
        'password_confirmation': password,
        'display_name': 'Test Partner',
      });
      expect(find.widgetWithText(FilledButton, 'Sign in'), findsOneWidget);
      expect(
        find.text('Request received. You can try signing in now.'),
        findsOneWidget,
      );
    },
  );
}
