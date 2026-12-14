import 'package:dateapp/core/date_api.dart';
import 'package:dio/dio.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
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
