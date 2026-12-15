import 'dart:async';
import 'dart:typed_data';

import 'package:dateapp/core/date_api.dart';
import 'package:dateapp/core/session.dart';
import 'package:dateapp/features/couple/couple_page.dart';
import 'package:dateapp/features/location/foreground_sync.dart';
import 'package:dateapp/features/location/location_state.dart';
import 'package:dateapp/features/photos/photos.dart';
import 'package:dio/dio.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

class _FakeApi extends DateApi {
  _FakeApi()
    : super(
        const FlutterSecureStorage(),
        client: Dio(BaseOptions(baseUrl: 'http://127.0.0.1:3000')),
      );

  static final scope = Object();

  @override
  Object? get sessionScope => scope;

  @override
  Future<String> accessToken() async => 'synthetic-token';
}

class _FakeSession extends SessionController {
  @override
  Future<JsonMap?> build() async => {'id': 'user-a', 'display_name': 'Alex'};
}

class _FakeSocket implements EventSocket {
  final _controller = StreamController<dynamic>();

  @override
  Stream<dynamic> get stream => _controller.stream;

  @override
  Future<void> get ready async {}

  @override
  Future<void> close() async {
    if (!_controller.isClosed) await _controller.close();
  }

  void emit(String frame) => _controller.add(frame);

  Future<void> drop() => _controller.close();
}

void main() {
  testWidgets('websocket events refresh resources and reconnect after loss', (
    tester,
  ) async {
    FlutterSecureStorage.setMockInitialValues({});
    final sockets = <_FakeSocket>[];
    Future<EventSocket> connect(Uri uri, Map<String, String> headers) async {
      expect(uri.path, '/v1/events');
      expect(headers['Authorization'], 'Bearer synthetic-token');
      final socket = _FakeSocket();
      sockets.add(socket);
      return socket;
    }

    var coupleBuilds = 0;
    var locationBuilds = 0;
    var photoBuilds = 0;
    var latestBuilds = 0;
    var imageBuilds = 0;
    final location = LocationState({
      'enabled': false,
      'partner_enabled': false,
      'own': null,
      'partner': null,
      'distance_m': null,
    });

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          apiProvider.overrideWithValue(_FakeApi()),
          sessionProvider.overrideWith(_FakeSession.new),
          coupleProvider.overrideWith((ref) async {
            coupleBuilds++;
            return null;
          }),
          locationProvider.overrideWith((ref) async {
            locationBuilds++;
            return location;
          }),
          photoPageProvider.overrideWith((ref, before) async {
            photoBuilds++;
            return {'items': <Object>[], 'next_before': null};
          }),
          latestReceivedProvider.overrideWith((ref) async {
            latestBuilds++;
            return null;
          }),
          imageProvider.overrideWith((ref, path) async {
            imageBuilds++;
            return Uint8List(0);
          }),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: ForegroundSync(
              connectSocket: connect,
              child: Consumer(
                builder: (context, ref, _) {
                  ref.watch(coupleProvider);
                  ref.watch(locationProvider);
                  ref.watch(photoPageProvider(null));
                  ref.watch(latestReceivedProvider);
                  ref.watch(imageProvider('/v1/photos/test'));
                  return const SizedBox.shrink();
                },
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(sockets, hasLength(1));
    final initial = (
      coupleBuilds,
      locationBuilds,
      photoBuilds,
      latestBuilds,
      imageBuilds,
    );
    expect(initial.$1, greaterThanOrEqualTo(1));

    sockets.single.emit('{"type":"invalidate","resource":"location"}');
    await tester.pumpAndSettle();
    expect(locationBuilds, initial.$2 + 1);
    expect(coupleBuilds, initial.$1);
    expect(photoBuilds, initial.$3);

    sockets.single.emit('{"type":"invalidate","resource":"photos"}');
    await tester.pumpAndSettle();
    expect(photoBuilds, initial.$3 + 1);
    expect(latestBuilds, initial.$4 + 1);
    expect(imageBuilds, initial.$5);

    sockets.single.emit('{"type":"invalidate","resource":"couple"}');
    await tester.pumpAndSettle();
    expect(coupleBuilds, initial.$1 + 1);
    expect(locationBuilds, initial.$2 + 2);
    expect(photoBuilds, initial.$3 + 2);
    expect(latestBuilds, initial.$4 + 2);
    expect(imageBuilds, initial.$5 + 1);

    sockets.single.emit('not-json');
    sockets.single.emit('{"type":"invalidate","resource":"unknown"}');
    await tester.pumpAndSettle();
    expect(coupleBuilds, initial.$1 + 1);

    await sockets.single.drop();
    await tester.pump();
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    expect(sockets, hasLength(2));
    final beforeResync = (
      coupleBuilds,
      locationBuilds,
      photoBuilds,
      latestBuilds,
      imageBuilds,
    );
    sockets.last.emit('{"type":"invalidate","resource":"all"}');
    await tester.pumpAndSettle();
    expect(coupleBuilds, greaterThanOrEqualTo(beforeResync.$1 + 1));
    expect(locationBuilds, greaterThanOrEqualTo(beforeResync.$2 + 1));
    expect(photoBuilds, greaterThanOrEqualTo(beforeResync.$3 + 1));
    expect(latestBuilds, greaterThanOrEqualTo(beforeResync.$4 + 1));
    expect(imageBuilds, greaterThanOrEqualTo(beforeResync.$5 + 1));

    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
  });
}
