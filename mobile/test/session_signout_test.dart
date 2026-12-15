import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:dateapp/core/date_api.dart';
import 'package:dateapp/core/session.dart';
import 'package:dateapp/main.dart';
import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

const _acknowledged =
    'Signed out on this device. The server acknowledged the sign-out request.';
const _unconfirmed =
    'Signed out on this device. Remote revocation could not be confirmed.';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  for (final (status, deleteFails, writeFails) in [
    (204, false, false),
    (null, false, false),
    (null, true, false),
    (null, true, true),
  ]) {
    testWidgets(
      'local logout with held ${status ?? 'offline'} result (delete/write fault: $deleteFails/$writeFails)',
      (tester) async {
        final storage = _Storage()
          ..failDelete = deleteFails
          ..failWrite = writeFails;
        final before = storage.value;
        final notice = deleteFails
            ? 'Signed out of the app, but stored credentials could not be confirmed cleared. Remote revocation could not be confirmed.'
            : (status == 204 ? _acknowledged : _unconfirmed);
        final logoutEntered = Completer<void>();
        final releaseLogout = Completer<void>();
        var logouts = 0;
        final api = _api(storage, (options, reply) async {
          switch ((options.path, options.method)) {
            case ('/v1/auth/logout', 'POST'):
              logouts++;
              expect(options.data, {'refresh_token': 'old-refresh'});
              logoutEntered.complete();
              await releaseLogout.future;
              if (status == null) {
                reply.reject(_offline(options));
              } else {
                reply.resolve(_response(options, status, null));
              }
            default:
              _signedInRoutes(options, reply);
          }
        });
        final container = await _openProfile(tester, api);
        try {
          await tester.tap(find.text('Sign out'));
          await tester.pumpAndSettle();
          expect(logoutEntered.isCompleted, isTrue);
          expect(find.text('Make room for two.'), findsOneWidget);
          expect(find.text('old@example.test'), findsNothing);
          expect(container.read(sessionProvider).value, isNull);
          expect(container.read(activeSessionScopeProvider), isNull);
          expect(api.sessionScope, isNull);
          if (deleteFails) {
            expect(
              storage.value,
              writeFails ? before : isNot(contains('old-refresh')),
            );
            expect(storage.writes, 1);
          } else {
            expect(storage.value, isNull);
            expect(storage.writes, 0);
          }
          expect(storage.deletes, 1);
          expect(logouts, 1);
          await expectLater(api.accessToken(), throwsStateError);
          expect(await api.restore(), isNull);
          expect(find.text(_acknowledged), findsNothing);
          expect(find.text(_unconfirmed), findsNothing);
        } finally {
          releaseLogout.complete();
          await tester.pumpAndSettle();
        }
        expect(find.text('Make room for two.'), findsOneWidget);
        expect(find.text(notice), findsOneWidget);
        for (final other in [
          _acknowledged,
          _unconfirmed,
        ].where((text) => text != notice)) {
          expect(find.text(other), findsNothing);
        }
        expect(container.read(sessionProvider).value, isNull);
        expect(storage.deletes, 1);
        expect(logouts, 1);
      },
    );
  }

  test(
    'a pending profile edit is discarded before remote logout replies',
    () async {
      final storage = _Storage();
      final renameEntered = Completer<void>();
      final releaseRename = Completer<void>();
      final logoutEntered = Completer<void>();
      final releaseLogout = Completer<void>();
      var renames = 0;
      final api = _api(storage, (options, reply) async {
        switch ((options.path, options.method)) {
          case ('/v1/me', 'PATCH'):
            renames++;
            expect(options.headers['Authorization'], 'Bearer old-access');
            renameEntered.complete();
            await releaseRename.future;
            _respond(options, reply, 200, {
              'id': 'old',
              'display_name': 'Late name',
            });
          case ('/v1/auth/logout', 'POST'):
            logoutEntered.complete();
            await releaseLogout.future;
            _respond(options, reply, 204, null);
          default:
            _signedInRoutes(options, reply);
        }
      });
      final container = ProviderContainer(
        overrides: [apiProvider.overrideWithValue(api)],
      );
      addTearDown(container.dispose);
      await container.read(sessionProvider.future);
      final session = container.read(sessionProvider.notifier);
      final rename = expectLater(session.rename('Late name'), throwsStateError);
      await renameEntered.future;
      final logout = session.signOut();
      await logoutEntered.future;
      try {
        releaseRename.complete();
        await rename;
        expect(container.read(sessionProvider).value, isNull);
        expect(renames, 1);
      } finally {
        releaseLogout.complete();
        await logout;
      }
    },
  );

  testWidgets(
    'a late offline outcome does not announce or change the new account',
    (tester) async {
      final storage = _Storage();
      final releaseLogout = Completer<void>();
      var logouts = 0;
      final api = _api(storage, (options, reply) async {
        switch (options.path) {
          case '/v1/auth/logout':
            logouts++;
            await releaseLogout.future;
            reply.reject(_offline(options));
          case '/v1/auth/login':
            _respond(options, reply, 200, _tokens('new'));
          default:
            _signedInRoutes(options, reply);
        }
      });
      final container = await _openProfile(tester, api);
      await tester.tap(find.text('Sign out'));
      await tester.pumpAndSettle();
      expect(find.text('Make room for two.'), findsOneWidget);

      final signIn = container
          .read(sessionProvider.notifier)
          .signIn('new@example.test', 'test-only');
      await tester.pumpAndSettle();
      await signIn;
      final scope = api.sessionScope;
      releaseLogout.complete();
      await tester.pumpAndSettle();
      expect(find.text('Your shared space'), findsOneWidget);
      expect(find.text(_unconfirmed), findsNothing);
      expect(find.text(_acknowledged), findsNothing);
      expect(container.read(sessionProvider).value?['id'], 'new');
      expect(api.sessionScope, same(scope));
      expect(await api.accessToken(), 'new-access');
      expect(storage.value, contains('new-refresh'));
      expect((logouts, storage.deletes), (1, 1));
    },
  );

  for (final (delete, failWrite) in [
    ('removes record', false),
    ('reports success but retains record', false),
    ('throws', true),
  ]) {
    test(
      'Android sign-out with failed floor advance: delete $delete',
      () async {
        debugDefaultTargetPlatformOverride = TargetPlatform.android;
        const channel = MethodChannel('app.dateapp.dateapp/session_generation');
        final messenger =
            TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
        var advances = 0;
        messenger.setMockMethodCallHandler(channel, (call) async {
          if (call.method == 'read') return 0;
          expect(call.method, 'advance');
          expect(call.arguments, 0);
          advances++;
          throw PlatformException(code: 'generation_unavailable');
        });
        addTearDown(() {
          messenger.setMockMethodCallHandler(channel, null);
          debugDefaultTargetPlatformOverride = null;
        });
        final storage = _Storage()
          ..retainOnDelete = delete == 'reports success but retains record'
          ..failDelete = delete == 'throws'
          ..failWrite = failWrite;
        final before = storage.value;
        var profiles = 0;
        var logouts = 0;
        DateApi open() => _api(storage, (options, reply) {
          switch ((options.path, options.method)) {
            case ('/v1/me', 'GET'):
              expect(options.headers['Authorization'], 'Bearer old-access');
              profiles++;
              _signedInRoutes(options, reply);
            case ('/v1/auth/logout', 'POST'):
              expect(options.data, {'refresh_token': 'old-refresh'});
              logouts++;
              _respond(options, reply, 204, null);
            default:
              fail('Unexpected fixture route: ${options.path}');
          }
        });
        final api = open();
        expect((await api.restore())?['id'], 'old');
        expect(await api.signOut(), (
          localCleanupConfirmed: false,
          remoteAcknowledged: true,
        ));
        expect(api.sessionScope, isNull);
        await expectLater(api.accessToken(), throwsStateError);
        expect(await api.restore(), isNull);
        expect((advances, storage.deletes), (1, 1));

        if (failWrite) {
          // Every persistent operation failed; only this process is fenced.
          expect(storage.writes, 1);
          expect(storage.value, before);
        } else {
          final restarted = open();
          expect(await restarted.restore(), isNull);
          expect(restarted.sessionScope, isNull);
          expect(
            storage.value,
            storage.retainOnDelete ? 'rotation-pending' : null,
          );
        }
        expect((profiles, logouts), (1, 1));
      },
    );
  }

  for (final hold in ['none', 'refresh response', 'replacement write']) {
    test(
      'Android restart rejects credentials despite delete failure (holding: $hold)',
      () async {
        final rotating = hold != 'none';
        final writing = hold == 'replacement write';
        debugDefaultTargetPlatformOverride = TargetPlatform.android;
        const channel = MethodChannel('app.dateapp.dateapp/session_generation');
        final messenger =
            TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
        var floor = 0;
        messenger.setMockMethodCallHandler(channel, (call) async {
          if (call.method == 'read') return floor;
          expect(call.method, 'advance');
          expect(call.arguments, floor);
          return ++floor;
        });
        addTearDown(() {
          messenger.setMockMethodCallHandler(channel, null);
          debugDefaultTargetPlatformOverride = null;
        });
        final storage = _Storage()..failDelete = true;
        final before = storage.value;
        final entered = Completer<void>();
        final release = Completer<void>();
        if (writing) {
          storage.afterWrite = () async {
            entered.complete();
            await release.future;
            throw StateError('Replacement write fixture failed after writing');
          };
        }
        var refreshes = 0;
        var logouts = 0;
        var profiles = 0;
        DateApi open() => _api(storage, (options, reply) async {
          switch ((options.path, options.method)) {
            case ('/v1/me', 'PATCH'):
              _respond(options, reply, 401, null);
            case ('/v1/me', 'GET'):
              profiles++;
              _signedInRoutes(options, reply);
            case ('/v1/auth/refresh', 'POST'):
              refreshes++;
              if (!writing) {
                entered.complete();
                await release.future;
              }
              _respond(options, reply, 200, _tokens('late'));
            case ('/v1/auth/logout', 'POST'):
              logouts++;
              _respond(options, reply, 204, null);
            default:
              fail('Unexpected fixture route: ${options.path}');
          }
        });
        final api = open();
        expect((await api.restore())?['id'], 'old');
        Future<void>? pending;
        if (rotating) {
          pending = expectLater(
            api.request<void>('/v1/me', method: 'PATCH'),
            throwsStateError,
          );
          await entered.future;
        }
        var settled = false;
        final signOut = api.signOut().then((result) {
          settled = true;
          return result;
        });
        try {
          if (rotating) {
            // Drain the fixture's storage microtasks, not the held response/write.
            await Future<void>(() {});
            expect(settled, !writing);
          } else {
            await signOut;
          }
          expect(api.sessionScope, isNull);
          await expectLater(api.accessToken(), throwsStateError);
          expect(await open().restore(), isNull);
          expect(storage.value, writing ? contains('late-refresh') : before);
          expect(storage.deletes, writing ? 0 : 1);
          expect(floor, rotating ? 2 : 1);
          expect(profiles, 1);
        } finally {
          release.complete();
          await pending;
          await signOut;
        }
        expect(await signOut, (
          localCleanupConfirmed: false,
          remoteAcknowledged: !rotating,
        ));
        expect(storage.deletes, 1);
        expect(
          (refreshes, logouts, storage.writes),
          (rotating ? 1 : 0, rotating ? 0 : 1, writing ? 1 : 0),
        );
        expect(await api.restore(), isNull);
      },
    );
  }
}

Future<ProviderContainer> _openProfile(WidgetTester tester, DateApi api) async {
  tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
  FlutterSecureStorage.setMockInitialValues({});
  await tester.pumpWidget(
    ProviderScope(
      overrides: [apiProvider.overrideWithValue(api)],
      child: const MyApp(),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.text('Profile'));
  await tester.pumpAndSettle();
  final email = find.text('old@example.test');
  expect(email, findsOneWidget);
  final container = ProviderScope.containerOf(
    tester.element(email),
    listen: false,
  );
  expect(container.read(sessionProvider).value?['id'], 'old');
  await tester.ensureVisible(find.text('Sign out'));
  return container;
}

DateApi _api(
  _Storage storage,
  FutureOr<void> Function(RequestOptions, RequestInterceptorHandler) route,
) {
  final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
  dio.interceptors.add(InterceptorsWrapper(onRequest: route));
  return DateApi(storage, client: dio);
}

JsonMap _tokens(String id) => {
  'access_token': '$id-access',
  'refresh_token': '$id-refresh',
  'expires_in': 900,
};

DioException _offline(RequestOptions options) => DioException.connectionError(
  requestOptions: options,
  reason: 'Offline fixture',
  error: const SocketException('Offline fixture'),
);

Response<dynamic> _response(RequestOptions options, int status, Object? body) =>
    Response(requestOptions: options, statusCode: status, data: body);

void _respond(
  RequestOptions options,
  RequestInterceptorHandler reply,
  int status,
  Object? body,
) {
  final response = _response(options, status, body);
  if (status >= 400) {
    reply.reject(
      DioException.badResponse(
        statusCode: status,
        requestOptions: options,
        response: response,
      ),
    );
  } else {
    reply.resolve(response);
  }
}

void _signedInRoutes(RequestOptions options, RequestInterceptorHandler reply) {
  final id = options.headers['Authorization'] == 'Bearer new-access'
      ? 'new'
      : 'old';
  switch (options.path) {
    case '/v1/me':
      _respond(options, reply, 200, {
        'id': id,
        'email': '$id@example.test',
        'display_name': 'Private name',
      });
    case '/v1/location':
    case '/v1/couple':
    case '/v1/users/old/avatar':
      _respond(options, reply, 404, null);
    default:
      fail('Unexpected fixture route: ${options.path}');
  }
}

class _Storage implements FlutterSecureStorage {
  String? value = jsonEncode({
    'access': 'old-access',
    'refresh': 'old-refresh',
    'valid_until': '2099-01-01T00:00:00Z',
  });
  var deletes = 0;
  var writes = 0;
  var failDelete = false;
  var retainOnDelete = false;
  var failWrite = false;
  Future<void> Function()? afterWrite;

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      switch (invocation.memberName) {
        #read => Future.value(value),
        #write => Future<void>.sync(() async {
          writes++;
          if (failWrite) throw StateError('Secure write fixture failed');
          value = invocation.namedArguments[#value] as String?;
          await afterWrite?.call();
        }),
        #delete => Future<void>.sync(() {
          deletes++;
          if (failDelete) throw StateError('Secure delete fixture failed');
          if (!retainOnDelete) value = null;
        }),
        _ => super.noSuchMethod(invocation),
      };
}
