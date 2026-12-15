import 'dart:async';
import 'dart:typed_data';

import 'package:dateapp/core/date_api.dart';
import 'package:dateapp/core/session.dart';
import 'package:dateapp/features/photos/photos.dart';
import 'package:dio/dio.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final ({int status, bool sameAccount}) scenario in [
    (status: 401, sameAccount: false),
    (status: 200, sameAccount: true),
  ]) {
    test(
      'pending private work is discarded on session replacement: $scenario',
      () async {
        FlutterSecureStorage.setMockInitialValues({});
        const storage = FlutterSecureStorage();
        final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
        final entered = Completer<void>();
        final release = Completer<void>();
        var signIns = 0;
        var privateSends = 0;
        dio.interceptors.add(
          InterceptorsWrapper(
            onRequest: (options, handler) async {
              void complete(int status, Object? data) => handler.resolve(
                Response(
                  requestOptions: options,
                  statusCode: status,
                  data: data,
                ),
              );
              switch (options.path) {
                case '/v1/auth/login':
                  signIns++;
                  complete(200, {
                    'access_token': 'access-$signIns',
                    'refresh_token': 'refresh-$signIns',
                    'expires_in': 900,
                  });
                case '/v1/auth/logout':
                  complete(204, null);
                case '/v1/me':
                  complete(200, {'id': 'test-user', 'display_name': 'Test'});
                case '/fixture/private':
                  privateSends++;
                  if (privateSends > 1) {
                    complete(200, <String, dynamic>{});
                    return;
                  }
                  entered.complete();
                  await release.future;
                  if (scenario.status == 401) {
                    handler.reject(
                      DioException.badResponse(
                        statusCode: 401,
                        requestOptions: options,
                        response: Response(
                          requestOptions: options,
                          statusCode: 401,
                        ),
                      ),
                    );
                  } else {
                    complete(200, <String, dynamic>{});
                  }
                default:
                  fail('Unexpected fixture path ${options.path}');
              }
            },
          ),
        );
        final api = DateApi(storage, client: dio);
        await api.signIn('first@example.test', 'test-only');
        final pending = api.request<JsonMap>(
          '/fixture/private',
          method: 'POST',
        );
        final outcome = pending.then<Object?>(
          (response) => response,
          onError: (Object error) => error,
        );
        await entered.future;
        await api.signOut();
        await api.signIn(
          scenario.sameAccount ? 'first@example.test' : 'second@example.test',
          'test-only',
        );
        release.complete();
        final result = await outcome;
        expect(privateSends, 1, reason: 'Obsolete work must never be resent');
        expect(result, isA<StateError>());
        expect(await api.accessToken(), 'access-2');
        expect((await storage.readAll()).values.single, contains('refresh-2'));
      },
    );
  }

  test('failed login does not discard the active session', () async {
    FlutterSecureStorage.setMockInitialValues({});
    const storage = FlutterSecureStorage();
    final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
    var logins = 0;
    dio.interceptors.add(
      InterceptorsWrapper(
        onRequest: (options, handler) {
          switch (options.path) {
            case '/v1/auth/login':
              if (++logins == 2) {
                handler.reject(
                  DioException.badResponse(
                    statusCode: 401,
                    requestOptions: options,
                    response: _fixtureResponse(options, null, status: 401),
                  ),
                );
              } else {
                handler.resolve(_fixtureResponse(options, _tokens('active')));
              }
            case '/v1/me':
              handler.resolve(_fixtureResponse(options, {'id': 'active'}));
            default:
              fail('Unexpected fixture path ${options.path}');
          }
        },
      ),
    );
    final api = DateApi(storage, client: dio);
    await api.signIn('first@example.test', 'test-only');
    final scope = api.sessionScope;
    await expectLater(
      api.signIn('second@example.test', 'not-valid'),
      throwsA(isA<DioException>()),
    );
    expect(api.sessionScope, same(scope));
    expect(await api.accessToken(), 'access-active');
    expect((await storage.readAll()).values.single, contains('refresh-active'));
  });

  test('late renewal cannot persist into a replacement session', () async {
    FlutterSecureStorage.setMockInitialValues({});
    const storage = FlutterSecureStorage();
    final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
    final entered = Completer<void>();
    final release = Completer<void>();
    var signIns = 0;
    var fixtureSends = 0;
    dio.interceptors.add(
      InterceptorsWrapper(
        onRequest: (options, handler) async {
          switch (options.path) {
            case '/v1/auth/login':
              handler.resolve(
                _fixtureResponse(options, _tokens('${++signIns}')),
              );
            case '/v1/me':
              handler.resolve(_fixtureResponse(options, {'id': 'fixture'}));
            case '/v1/auth/refresh':
              entered.complete();
              await release.future;
              handler.resolve(_fixtureResponse(options, _tokens('late')));
            case '/fixture/private':
              fixtureSends++;
              handler.reject(
                DioException.badResponse(
                  statusCode: 401,
                  requestOptions: options,
                  response: _fixtureResponse(options, null, status: 401),
                ),
              );
            default:
              fail('Unexpected fixture path ${options.path}');
          }
        },
      ),
    );
    final api = DateApi(storage, client: dio);
    await api.signIn('first@example.test', 'test-only');
    final pending = expectLater(
      api.request<void>('/fixture/private'),
      throwsStateError,
    );
    await entered.future;
    await api.signIn('second@example.test', 'test-only');
    release.complete();
    await pending;
    expect(fixtureSends, 1);
    expect(await api.accessToken(), 'access-2');
    expect((await storage.readAll()).values.single, contains('refresh-2'));
  });

  test('an already dispatched storage write cannot resurrect logout', () async {
    final storage = _HeldStorage();
    final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
    dio.interceptors.add(
      InterceptorsWrapper(
        onRequest: (options, handler) {
          if (options.path != '/v1/auth/login') {
            fail('Unexpected fixture path ${options.path}');
          }
          handler.resolve(_fixtureResponse(options, _tokens('first')));
        },
      ),
    );
    final api = DateApi(storage, client: dio);
    final pending = expectLater(
      api.signIn('fixture@example.test', 'test-only'),
      throwsStateError,
    );
    await storage.entered.future;
    final logout = api.signOut();
    storage.release.complete();
    await logout;
    await pending;
    expect(storage.value, isNull);
    expect(api.sessionScope, isNull);
    await expectLater(api.accessToken(), throwsStateError);
  });

  test(
    'a listened private image reloads when the session scope changes',
    () async {
      FlutterSecureStorage.setMockInitialValues({});
      const storage = FlutterSecureStorage();
      final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
      var signIns = 0;
      var requests = 0;
      dio.interceptors.add(
        InterceptorsWrapper(
          onRequest: (options, handler) {
            switch (options.path) {
              case '/v1/auth/login':
                handler.resolve(
                  _fixtureResponse(options, _tokens('${++signIns}')),
                );
              case '/v1/auth/logout':
                handler.resolve(_fixtureResponse(options, null, status: 204));
              case '/v1/me':
                handler.resolve(_fixtureResponse(options, {'id': 'same-user'}));
              case '/fixture/image':
                requests++;
                handler.resolve(
                  _fixtureResponse(options, Uint8List.fromList([signIns])),
                );
              default:
                fail('Unexpected fixture path ${options.path}');
            }
          },
        ),
      );
      final api = DateApi(storage, client: dio);
      final container = ProviderContainer(
        overrides: [apiProvider.overrideWithValue(api)],
      );
      addTearDown(container.dispose);
      await container.read(sessionProvider.future);
      final session = container.read(sessionProvider.notifier);
      await session.signIn('fixture@example.test', 'test-only');
      final image = imageProvider('/fixture/image');
      final subscription = container.listen(image, (_, _) {});
      addTearDown(subscription.close);
      expect(await container.read(image.future), [1]);
      await session.signOut();
      await session.signIn('fixture@example.test', 'test-only');
      expect(await container.read(image.future), [2]);
      expect(requests, 2);
    },
  );

  test(
    'concurrent 401 responses share one rotation; logout deletes storage',
    () async {
      FlutterSecureStorage.setMockInitialValues({});
      const storage = FlutterSecureStorage();
      final dio = Dio(BaseOptions(baseUrl: 'https://example.test'));
      var refreshes = 0;
      var expired = false;
      var logouts = 0;
      JsonMap tokens(String version) => {
        'access_token': 'access-$version',
        'refresh_token': 'refresh-$version',
        'expires_in': 900,
      };
      dio.interceptors.add(
        InterceptorsWrapper(
          onRequest: (request, handler) async {
            void ok(Object? data, {int status = 200}) => handler.resolve(
              Response(requestOptions: request, data: data, statusCode: status),
            );
            switch (request.path) {
              case '/v1/auth/login':
                expect(request.data, {
                  'email': 'a@example.test',
                  'password': 'test-only',
                });
                ok(tokens('old'));
              case '/v1/auth/refresh':
                expect(request.data, {'refresh_token': 'refresh-old'});
                refreshes++;
                await Future<void>.delayed(const Duration(milliseconds: 10));
                ok(tokens('new'));
              case '/v1/me':
                if (request.headers['Authorization'] == 'Bearer access-old' &&
                    expired) {
                  handler.reject(
                    DioException.badResponse(
                      statusCode: 401,
                      requestOptions: request,
                      response: Response(
                        requestOptions: request,
                        statusCode: 401,
                      ),
                    ),
                  );
                } else {
                  expect(
                    request.headers['Authorization'],
                    expired ? 'Bearer access-new' : 'Bearer access-old',
                  );
                  ok({'id': 'test-user', 'display_name': 'Alex'});
                }
              case '/v1/auth/logout':
                expect(request.data, {'refresh_token': 'refresh-new'});
                logouts++;
                ok(null, status: 204);
              default:
                fail('Unexpected path ${request.path}');
            }
          },
        ),
      );
      final api = DateApi(storage, client: dio);
      expect(
        (await api.signIn('a@example.test', 'test-only'))['display_name'],
        'Alex',
      );
      expired = true;
      await Future.wait([api.me(), api.me()]);
      expect(refreshes, 1);
      expect((await storage.readAll()).values.single, contains('refresh-new'));
      await api.signOut();
      expect(logouts, 1);
      expect(await storage.readAll(), isEmpty);
      expect(await api.restore(), isNull);
    },
  );
}

JsonMap _tokens(String v) => {
  'access_token': 'access-$v',
  'refresh_token': 'refresh-$v',
  'expires_in': 900,
};

Response<dynamic> _fixtureResponse(
  RequestOptions options,
  Object? data, {
  int status = 200,
}) => Response(requestOptions: options, statusCode: status, data: data);

class _HeldStorage implements FlutterSecureStorage {
  final entered = Completer<void>();
  final release = Completer<void>();
  String? value;

  Future<void> _write(String? next) async {
    entered.complete();
    await release.future;
    value = next;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      switch (invocation.memberName) {
        #write => _write(invocation.namedArguments[#value] as String?),
        #delete => Future<void>.sync(() => value = null),
        _ => super.noSuchMethod(invocation),
      };
}
