import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:dateapp/core/date_api.dart';
import 'package:dateapp/core/session.dart';
import 'package:dateapp/main.dart';
import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('Android rotation generation', () {
    const channel = MethodChannel('app.dateapp.dateapp/session_generation');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    late int floor;
    late Object? Function(MethodCall) advance;

    setUp(() {
      floor = 0;
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      advance = (call) {
        expect(call.arguments, floor);
        return ++floor;
      };
      messenger.setMockMethodCallHandler(channel, (call) async {
        switch (call.method) {
          case 'read':
            expect(call.arguments, isNull);
            return floor;
          case 'advance':
            return advance(call);
          default:
            fail('Unexpected generation method ${call.method}');
        }
      });
    });

    tearDown(() {
      messenger.setMockMethodCallHandler(channel, null);
      debugDefaultTargetPlatformOverride = null;
    });

    for (final lostResponse in [true, false]) {
      test(
        'fresh API cannot replay after ${lostResponse ? 'a lost response' : 'a failed replacement write'} and failed cleanup',
        () async {
          final storage = _Storage(expired: true)
            ..failDelete = true
            ..ignoreMarkerWrite = true;
          final before = storage.value;
          var rotations = 0;
          DateApi open() => _api(storage, (options) {
            expect(options.path, '/v1/auth/refresh');
            expect(options.data, {'refresh_token': 'old-refresh'});
            rotations++;
            if (lostResponse) throw _receiveTimeout(options);
            storage.beforeWrite = (_) async =>
                throw StateError('Secure storage write failed');
            return _tokens;
          });
          final first = open();
          final outcome = await first.restore().then<Object?>(
            (value) => value,
            onError: (Object error) => error,
          );
          final restarted = open();
          final restored = await restarted.restore().then<Object?>(
            (value) => value,
            onError: (Object error) => error,
          );
          expect(
            rotations,
            1,
            reason: 'A fresh API must not resend the old refresh',
          );
          expect((outcome, restored), (null, null));
          expect((first.sessionScope, restarted.sessionScope), (null, null));
          expect(storage.value, before);
          expect(
            (floor, rotations, storage.writes, storage.deletes),
            (1, 1, lostResponse ? 0 : 1, 1),
          );
        },
      );
    }

    test('another refresh joins a pending replacement write without un-fencing the earlier record', () async {
      final entered = Completer<void>();
      final release = Completer<void>();
      final storage = _Storage(expired: true)
        ..ignoreMarkerWrite = true
        ..beforeWrite = (value) async {
          if (!value!.contains('new-refresh')) return;
          if (entered.isCompleted) {
            fail('A second replacement write was started');
          }
          entered.complete();
          await release.future;
        };
      final before = storage.value;
      var rotations = 0;
      var profileReads = 0;
      DateApi open() => _api(storage, (options) {
        if (options.path == '/v1/auth/refresh') {
          expect(options.data, {'refresh_token': 'old-refresh'});
          rotations++;
          return _tokens;
        }
        expect(options.path, '/v1/me');
        expect(options.headers['Authorization'], 'Bearer new-access');
        profileReads++;
        return _profile;
      });
      final api = open();
      final initial = api.restore();
      await entered.future;
      var joinedCompleted = false;
      final joined = api.accessToken().whenComplete(
        () => joinedCompleted = true,
      );
      try {
        final restarted = _api(storage, (options) {
          rotations++;
          throw _receiveTimeout(options);
        });
        expect(await restarted.restore(), isNull);
        expect(
          rotations,
          1,
          reason: 'A fresh API must not resend the old refresh',
        );
        expect(restarted.sessionScope, isNull);
        expect(joinedCompleted, isFalse);
        expect(storage.value, before);
        expect(
          (floor, rotations, profileReads, storage.writes, storage.deletes),
          (1, 1, 0, 1, 0),
        );
      } finally {
        release.complete();
        expect(await initial, _profile);
        expect(await joined, 'new-access');
      }
      expect(await open().restore(), _profile);
      expect(
        (floor, rotations, profileReads, storage.writes, storage.deletes),
        (1, 1, 2, 1, 0),
      );
    });
    test('a pending sign-in write cannot reopen the old lifetime', () async {
      final requested = Completer<void>();
      final rateLimit = Completer<void>();
      final writing = Completer<void>();
      final save = Completer<void>();
      final storage = _Storage(expired: true)
        ..beforeWrite = (_) async {
          writing.complete();
          await save.future;
        };
      var rotations = 0;
      var reads = 0;
      DateApi open() => _api(storage, (options) async {
        switch (options.path) {
          case '/v1/auth/refresh':
            expect(options.data, {'refresh_token': 'old-refresh'});
            if (++rotations > 1) throw _receiveTimeout(options);
            requested.complete();
            await rateLimit.future;
            throw _httpError(options, 429);
          case '/v1/auth/login':
            return _tokens;
          case '/v1/me':
            expect(options.headers['Authorization'], 'Bearer new-access');
            reads++;
            return _profile;
          default:
            fail('Unexpected path ${options.path}');
        }
      });
      final api = open();
      final old = expectLater(api.restore(), throwsStateError);
      await requested.future;
      final signIn = api.signIn('fixture@example.test', 'test-only');
      await writing.future;
      try {
        await expectLater(api.accessToken(), throwsStateError);
        expect(await open().restore(), isNull);
        expect(
          (floor, rotations, reads, storage.writes, storage.deletes),
          (1, 1, 0, 1, 0),
        );
      } finally {
        rateLimit.complete();
        save.complete();
        await old;
        expect(await signIn, _profile);
      }
      expect(await open().restore(), _profile);
      expect(
        (floor, rotations, reads, storage.writes, storage.deletes),
        (1, 1, 2, 1, 0),
      );
    });

    for (final failure in ['commit failed', null, 0, '1']) {
      test(
        'unconfirmed generation advance blocks dispatch: $failure',
        () async {
          final storage = _Storage(expired: true);
          final before = storage.value;
          var requests = 0;
          advance = (_) {
            if (failure == 'commit failed') {
              throw PlatformException(code: 'generation_unavailable');
            }
            return failure;
          };
          final api = _api(storage, (options) {
            requests++;
            throw _receiveTimeout(options);
          });
          final outcome = await api.restore().then<Object?>(
            (value) => value,
            onError: (Object error) => error,
          );
          expect(requests, 0);
          expect(safeError(outcome!), _storageProblem);
          expect(storage.value, before);
          expect(
            (floor, requests, storage.writes, storage.deletes),
            (0, 0, 0, 0),
          );
        },
      );
    }

    for (final failure in ['offline', 'connect timeout', 'rate limited']) {
      test(
        '$failure can retry only after saving at the advanced generation',
        () async {
          final storage = _Storage(expired: true);
          var rotations = 0;
          final api = _api(storage, (options) {
            expect(options.path, '/v1/auth/refresh');
            expect(options.data, {'refresh_token': 'old-refresh'});
            if (++rotations > 1) return _tokens;
            throw switch (failure) {
              'offline' => DioException.connectionError(
                requestOptions: options,
                reason: 'Offline fixture',
                error: const SocketException('Offline fixture'),
              ),
              'connect timeout' => DioException.connectionTimeout(
                requestOptions: options,
                timeout: const Duration(seconds: 1),
              ),
              _ => _httpError(options, 429),
            };
          });
          await expectLater(api.restore(), throwsA(isA<DioException>()));
          final scope = api.sessionScope;
          expect(scope, isNotNull);
          expect(storage.value, contains('old-refresh'));
          expect(
            (floor, rotations, storage.writes, storage.deletes),
            (1, 1, 1, 0),
          );
          expect(await api.accessToken(), 'new-access');
          expect(api.sessionScope, same(scope));
          expect(storage.value, contains('new-refresh'));
          expect(
            (floor, rotations, storage.writes, storage.deletes),
            (2, 2, 2, 0),
          );
        },
      );
    }
  });

  for (final status in [null, 503]) {
    test(
      'restore preserves credentials on temporary profile failure: $status',
      () async {
        final storage = _Storage();
        final before = storage.value;
        var reads = 0;
        final api = _api(storage, (options) {
          expect(options.path, '/v1/me');
          expect(options.headers['Authorization'], 'Bearer old-access');
          if (++reads == 1) {
            if (status case final code?) throw _httpError(options, code);
            throw _receiveTimeout(options);
          }
          return _profile;
        });
        await expectLater(api.restore(), throwsA(isA<DioException>()));
        expect(storage.value, before);
        expect((storage.writes, storage.deletes, reads), (0, 0, 1));
        expect(await api.restore(), _profile);
        expect((storage.writes, storage.deletes, reads), (0, 0, 2));
      },
    );
  }

  for (final failure in ['offline', 'connect timeout', 'rate limited']) {
    test('$failure during refresh permits retry in the same session', () async {
      final storage = _Storage();
      final before = storage.value;
      var rotations = 0;
      var oldRequests = 0;
      var newRequests = 0;
      final api = _api(storage, (options) {
        if (options.path == '/v1/auth/refresh') {
          expect(options.data, {'refresh_token': 'old-refresh'});
          if (++rotations > 1) return _tokens;
          throw switch (failure) {
            'offline' => DioException.connectionError(
              requestOptions: options,
              reason: 'Offline fixture',
              error: const SocketException('Offline fixture'),
            ),
            'connect timeout' => DioException.connectionTimeout(
              requestOptions: options,
              timeout: const Duration(seconds: 1),
            ),
            _ => _httpError(options, 429),
          };
        }
        expect(options.path, '/v1/me');
        switch (options.headers['Authorization']) {
          case 'Bearer old-access':
            if (++oldRequests > 1) {
              expect(options.method, 'PATCH');
              expect(options.data, {'display_name': 'Renamed'});
              throw _httpError(options, 401);
            }
          case 'Bearer new-access':
            newRequests++;
            expect(options.method, 'PATCH');
            expect(options.data, {'display_name': 'Renamed'});
            return {..._profile, 'display_name': 'Renamed'};
          default:
            fail('Unexpected access credential');
        }
        return _profile;
      });
      final container = ProviderContainer(
        overrides: [apiProvider.overrideWithValue(api)],
      );
      addTearDown(container.dispose);
      expect(await container.read(sessionProvider.future), _profile);
      final scope = container.read(activeSessionScopeProvider);
      final session = container.read(sessionProvider.notifier);
      await expectLater(
        session.rename('Renamed'),
        throwsA(isA<DioException>()),
      );
      expect(storage.value, before);
      expect(container.read(sessionProvider).value, _profile);
      expect(container.read(activeSessionScopeProvider), same(scope));
      expect(
        (rotations, oldRequests, newRequests, storage.writes, storage.deletes),
        (1, 2, 0, 2, 0),
      );
      await session.rename('Renamed');
      expect(container.read(sessionProvider).value, {
        'id': 'fixture',
        'display_name': 'Renamed',
      });
      expect(container.read(activeSessionScopeProvider), same(scope));
      expect(storage.value, contains('new-refresh'));
      expect(
        (rotations, oldRequests, newRequests, storage.writes, storage.deletes),
        (2, 3, 1, 4, 0),
      );
    });
  }

  test('lost refresh response makes persisted credentials unusable', () async {
    final storage = _Storage(expired: true);
    var attempts = 0;
    final api = _api(storage, (options) {
      expect(options.path, '/v1/auth/refresh');
      expect(options.data, {'refresh_token': 'old-refresh'});
      expect(++attempts, 1);
      throw _receiveTimeout(options);
    });
    final outcome = await api.restore().then<Object?>(
      (profile) => profile,
      onError: (Object error) => error,
    );
    expect(storage.value, isNull, reason: 'The old secret may be spent');
    expect(outcome, isNull);
    expect(api.sessionScope, isNull);
    expect(await api.restore(), isNull);
    expect((attempts, storage.writes, storage.deletes), (1, 1, 1));
  });

  testWidgets(
    'Boot waits for Retry after a connection timeout, then offers sign-in after a lost rotation',
    (tester) async {
      final storage = _Storage(expired: true);
      final before = storage.value;
      var attempts = 0;
      final api = _api(storage, (options) {
        expect(options.path, '/v1/auth/refresh');
        expect(options.data, {'refresh_token': 'old-refresh'});
        if (++attempts == 1) {
          throw DioException.connectionTimeout(
            timeout: const Duration(seconds: 1),
            requestOptions: options,
          );
        }
        // The fixture consumed the old secret, but the response never arrives.
        expect(attempts, 2);
        throw _receiveTimeout(options);
      });
      await tester.pumpWidget(
        ProviderScope(
          overrides: [apiProvider.overrideWithValue(api)],
          child: const MyApp(),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.text(
          'Could not reach DateAPP. Check your connection and try again.',
        ),
        findsOneWidget,
      );
      expect(storage.value, before);
      expect((attempts, storage.writes, storage.deletes), (1, 2, 0));
      await tester.tap(find.text('Retry'));
      await tester.pumpAndSettle();
      expect(find.text('Sign in'), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
      expect(api.sessionScope, isNull);
      expect(storage.value, isNull);
      expect(await api.restore(), isNull);
      expect((attempts, storage.writes, storage.deletes), (2, 3, 1));
    },
  );

  test(
    'generic refresh 401 removes the active profile and does not retry',
    () async {
      final storage = _Storage();
      var reads = 0;
      var rotations = 0;
      final api = _api(storage, (options) {
        if (options.path == '/v1/auth/refresh') {
          expect(options.data, {'refresh_token': 'old-refresh'});
          rotations++;
          // Same server response for expiry, revocation or an already-used secret.
          throw _httpError(options, 401);
        }
        expect(options.path, '/v1/me');
        if (++reads == 1) return _profile;
        throw _httpError(options, 401);
      });
      final container = ProviderContainer(
        overrides: [apiProvider.overrideWithValue(api)],
      );
      addTearDown(container.dispose);
      expect(await container.read(sessionProvider.future), _profile);
      expect(container.read(activeSessionScopeProvider), isNotNull);
      final failure = await api.me().then<Object>(
        (value) => value,
        onError: (Object error) => error,
      );
      expect(container.read(sessionProvider).value, isNull);
      expect(safeError(failure), 'Your session ended. Sign in again.');
      expect(container.read(activeSessionScopeProvider), isNull);
      expect(storage.value, isNull);
      await expectLater(api.accessToken(), throwsStateError);
      expect(await api.restore(), isNull);
      expect((reads, rotations, storage.writes, storage.deletes), (2, 1, 1, 1));
    },
  );

  test('storage write fault after rotation cannot make restore resend the consumed secret', () async {
    final storage = _Storage(expired: true);
    var rotations = 0;
    final api = _api(storage, (options) {
      expect(options.path, '/v1/auth/refresh');
      expect(options.data, {'refresh_token': 'old-refresh'});
      expect(++rotations, 1);
      storage.failWrite = true;
      return _tokens;
    });
    expect(await api.restore(), isNull);
    expect(storage.value, isNull);
    expect(api.sessionScope, isNull);
    await expectLater(api.accessToken(), throwsStateError);
    expect(await api.restore(), isNull);
    expect((rotations, storage.writes, storage.deletes), (1, 2, 1));
  });

  test(
    'secure storage failure before dispatch leaves the old session retryable',
    () async {
      final storage = _Storage(expired: true)..failWrite = true;
      final before = storage.value;
      var rotations = 0;
      DateApi open() => _api(storage, (options) {
        if (options.path == '/v1/auth/refresh') {
          expect(options.data, {'refresh_token': 'old-refresh'});
          rotations++;
          return _tokens;
        }
        expect(options.path, '/v1/me');
        expect(options.headers['Authorization'], 'Bearer new-access');
        return _profile;
      });
      final first = open();
      final outcome = await first.restore().then<Object?>(
        (profile) => profile,
        onError: (Object error) => error,
      );
      expect(rotations, 0);
      expect(safeError(outcome!), _storageProblem);
      expect(storage.value, before);
      expect(storage.deletes, 0);
      storage.failWrite = false;
      expect(await open().restore(), _profile);
      expect(rotations, 1);
      expect(storage.value, contains('new-refresh'));
    },
  );

  test('restart cannot replay a refresh that has not returned', () async {
    final storage = _Storage(expired: true);
    final dispatched = Completer<void>();
    final release = Completer<void>();
    var rotations = 0;
    DateApi open() => _api(storage, (options) async {
      expect(options.path, '/v1/auth/refresh');
      expect(options.data, {'refresh_token': 'old-refresh'});
      if (++rotations == 1) {
        dispatched.complete();
        await release.future;
      }
      throw _receiveTimeout(options);
    });
    final original = open().restore();
    await dispatched.future;
    try {
      expect(await open().restore(), isNull);
      expect(rotations, 1);
    } finally {
      release.complete();
      await original;
    }
  });

  test(
    'restart cannot replay a lost refresh even when cleanup fails',
    () async {
      final storage = _Storage(expired: true)..failDelete = true;
      var rotations = 0;
      DateApi open() => _api(storage, (options) {
        expect(options.path, '/v1/auth/refresh');
        expect(options.data, {'refresh_token': 'old-refresh'});
        rotations++;
        throw _receiveTimeout(options);
      });
      final first = open();
      final restarted = open();
      for (final api in [first, restarted]) {
        await expectLater(
          api.restore(),
          throwsA(
            isA<StateError>().having(
              (error) => error.message,
              'message',
              'Secure storage delete failed',
            ),
          ),
        );
        expect(rotations, 1);
        expect(api.sessionScope, isNull);
      }
      expect(storage.value, isNot(contains('old-refresh')));
      storage.failDelete = false;
      expect(await restarted.restore(), isNull);
      expect(storage.value, isNull);
      expect((rotations, storage.writes, storage.deletes), (1, 1, 3));
    },
  );

  test(
    'failure to restore an unconsumed secret reports a storage problem',
    () async {
      final storage = _Storage(expired: true);
      var rotations = 0;
      DateApi open() => _api(storage, (options) {
        expect(options.path, '/v1/auth/refresh');
        rotations++;
        storage.failWrite = true;
        throw _httpError(options, 429);
      });
      final first = open();
      await expectLater(
        first.restore(),
        throwsA(
          predicate<Object>((error) => safeError(error) == _storageProblem),
        ),
      );
      expect(first.sessionScope, isNotNull);
      expect(rotations, 1);
      expect(storage.value, isNot(contains('old-refresh')));
      expect(await open().restore(), isNull);
      expect(rotations, 1);
    },
  );

  test('a late rate-limit rejection cannot recover the old record into a replacement session', () async {
    final storage = _Storage(expired: true);
    final dispatched = Completer<void>();
    final release = Completer<void>();
    final api = _api(storage, (options) async {
      switch (options.path) {
        case '/v1/auth/refresh':
          expect(options.data, {'refresh_token': 'old-refresh'});
          dispatched.complete();
          await release.future;
          throw _httpError(options, 429);
        case '/v1/auth/login':
          return _tokens;
        case '/v1/me':
          expect(options.headers['Authorization'], 'Bearer new-access');
          return _profile;
        default:
          fail('Unexpected path ${options.path}');
      }
    });
    final oldRestore = expectLater(api.restore(), throwsStateError);
    await dispatched.future;
    expect(await api.signIn('fixture@example.test', 'test-only'), _profile);
    final afterSignIn = (storage.value, storage.writes, storage.deletes);
    release.complete();
    await oldRestore;
    expect(await api.accessToken(), 'new-access');
    expect((storage.value, storage.writes, storage.deletes), afterSignIn);
  });
}

const _storageProblem =
    'Could not save your session on this device. Try again.';
const _profile = {'id': 'fixture', 'display_name': 'Test'};
const _tokens = {
  'access_token': 'new-access',
  'refresh_token': 'new-refresh',
  'expires_in': 900,
};

DateApi _api(
  _Storage storage,
  FutureOr<JsonMap> Function(RequestOptions) route,
) {
  final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
  dio.interceptors.add(
    InterceptorsWrapper(
      onRequest: (options, handler) async {
        try {
          handler.resolve(
            Response(
              requestOptions: options,
              statusCode: 200,
              data: await route(options),
            ),
          );
        } on DioException catch (error) {
          handler.reject(error);
        }
      },
    ),
  );
  return DateApi(storage, client: dio);
}

DioException _receiveTimeout(RequestOptions options) =>
    DioException.receiveTimeout(
      timeout: const Duration(seconds: 1),
      requestOptions: options,
    );

DioException _httpError(RequestOptions options, int status) =>
    DioException.badResponse(
      statusCode: status,
      requestOptions: options,
      response: Response(
        requestOptions: options,
        statusCode: status,
        data: {
          'error': switch (status) {
            401 => 'unauthorized',
            429 => 'rate_limited',
            _ => 'unavailable',
          },
        },
      ),
    );

class _Storage implements FlutterSecureStorage {
  _Storage({bool expired = false})
    : value = jsonEncode({
        'access': 'old-access',
        'refresh': 'old-refresh',
        'valid_until': expired
            ? '2000-01-01T00:00:00Z'
            : '2099-01-01T00:00:00Z',
      });

  String? value;
  var writes = 0;
  var deletes = 0;
  var failWrite = false;
  var failDelete = false;
  var ignoreMarkerWrite = false;
  Future<void> Function(String? value)? beforeWrite;

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      switch (invocation.memberName) {
        #read => Future.value(value),
        #write => Future<void>.sync(() async {
          writes++;
          if (failWrite) throw StateError('Secure storage write failed');
          final next = invocation.namedArguments[#value] as String?;
          if (ignoreMarkerWrite && next == 'rotation-pending') return;
          if (beforeWrite case final wait?) await wait(next);
          value = next;
        }),
        #delete => Future<void>.sync(() {
          deletes++;
          if (failDelete) throw StateError('Secure storage delete failed');
          value = null;
        }),
        _ => super.noSuchMethod(invocation),
      };
}
