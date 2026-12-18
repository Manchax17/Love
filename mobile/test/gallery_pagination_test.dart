import 'dart:async';
import 'dart:typed_data';

import 'package:dateapp/core/date_api.dart';
import 'package:dateapp/core/session.dart';
import 'package:dateapp/features/couple/couple_page.dart';
import 'package:dateapp/features/photos/gallery_page.dart';
import 'package:dateapp/features/photos/photos.dart';
import 'package:dio/dio.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

final _tinyPng = Uint8List.fromList([
  0x89,
  0x50,
  0x4e,
  0x47,
  0x0d,
  0x0a,
  0x1a,
  0x0a,
  0x00,
  0x00,
  0x00,
  0x0d,
  0x49,
  0x48,
  0x44,
  0x52,
  0x00,
  0x00,
  0x00,
  0x01,
  0x00,
  0x00,
  0x00,
  0x01,
  0x08,
  0x06,
  0x00,
  0x00,
  0x00,
  0x1f,
  0x15,
  0xc4,
  0x89,
  0x00,
  0x00,
  0x00,
  0x0a,
  0x49,
  0x44,
  0x41,
  0x54,
  0x78,
  0x9c,
  0x63,
  0x00,
  0x01,
  0x00,
  0x00,
  0x05,
  0x00,
  0x01,
  0x0d,
  0x0a,
  0x2d,
  0xb4,
  0x00,
  0x00,
  0x00,
  0x00,
  0x49,
  0x45,
  0x4e,
  0x44,
  0xae,
  0x42,
  0x60,
  0x82,
]);

JsonMap _photo(String id, String owner, String date) => {
  'id': id,
  'owner_id': owner,
  'created_at': '${date}T00:00:00Z',
};

class _FakeApi extends DateApi {
  _FakeApi(this._older, {this.deleteGate})
    : super(
        const FlutterSecureStorage(),
        client: Dio(BaseOptions(baseUrl: 'http://127.0.0.1:3000')),
      );

  static final scope = Object();
  final JsonMap _older;
  final Future<void> Function()? deleteGate;
  var deleteCalls = 0;

  @override
  Object? get sessionScope => scope;

  @override
  Future<String> accessToken() async => 'synthetic-token';

  @override
  Future<Response<T>> request<T>(
    String path, {
    String method = 'GET',
    Object? data,
    String? contentType,
    ResponseType? responseType,
  }) async {
    if (method == 'DELETE') {
      deleteCalls++;
      await deleteGate?.call();
      return Response<T>(requestOptions: RequestOptions(path: path));
    }
    final payload = path.contains('before=cursor-1')
        ? _older
        : <String, dynamic>{};
    return Response<T>(
      requestOptions: RequestOptions(path: path),
      data: payload as T,
    );
  }
}

class _FakeSession extends SessionController {
  @override
  Future<JsonMap?> build() async => {'id': 'user-a', 'display_name': 'Alex'};
}

void main() {
  testWidgets('a remotely deleted older page disappears after invalidation', (
    tester,
  ) async {
    FlutterSecureStorage.setMockInitialValues({});
    tester.view.physicalSize = const Size(1080, 4200);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    var firstPage = <String, dynamic>{
      'items': [_photo('photo-new', 'user-b', '2026-01-03')],
      'next_before': 'cursor-1',
    };
    final olderPage = <String, dynamic>{
      'items': [_photo('photo-old', 'user-b', '2026-01-01')],
      'next_before': null,
    };
    final container = ProviderContainer(
      overrides: [
        apiProvider.overrideWithValue(_FakeApi(olderPage)),
        sessionProvider.overrideWith(_FakeSession.new),
        coupleProvider.overrideWith(
          (ref) async => {
            'id': 'couple-1',
            'started_on': null,
            'days_together': null,
            'partner': {'id': 'user-b', 'display_name': 'Blair'},
          },
        ),
        photoPageProvider.overrideWith((ref, before) async => firstPage),
        latestReceivedProvider.overrideWith((ref) async => null),
        imageProvider.overrideWith((ref, path) async => _tinyPng),
      ],
    );
    addTearDown(container.dispose);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: GalleryPage()),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('2026-01-03'), findsOneWidget);
    await tester.tap(find.text('More photos'));
    await tester.pumpAndSettle();
    expect(find.text('2026-01-01'), findsOneWidget);

    // The partner deletes both photos; the next photos invalidation refetches
    // the first page instead of the locally accumulated older pages.
    firstPage = {'items': <Object>[], 'next_before': null};
    container.invalidate(photoPageProvider);
    await tester.pumpAndSettle();

    expect(find.text('2026-01-01'), findsNothing);
    expect(
      find.text('No photos yet. Start with a little moment from today.'),
      findsOneWidget,
    );

    // After the reset, paging again from the fresh cursor works normally.
    firstPage = {
      'items': [_photo('photo-new', 'user-b', '2026-01-03')],
      'next_before': 'cursor-1',
    };
    container.invalidate(photoPageProvider);
    await tester.pumpAndSettle();
    expect(find.text('2026-01-03'), findsOneWidget);
    await tester.tap(find.text('More photos'));
    await tester.pumpAndSettle();
    expect(find.text('2026-01-01'), findsOneWidget);
  });
  testWidgets('delete cannot be duplicated while its request is in flight', (
    tester,
  ) async {
    FlutterSecureStorage.setMockInitialValues({});
    tester.view.physicalSize = const Size(1080, 4200);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    var firstPage = <String, dynamic>{
      'items': [_photo('photo-own', 'user-a', '2026-01-04')],
      'next_before': null,
    };
    final gate = Completer<void>();
    final api = _FakeApi({
      'items': <Object>[],
      'next_before': null,
    }, deleteGate: () => gate.future);
    final container = ProviderContainer(
      overrides: [
        apiProvider.overrideWithValue(api),
        sessionProvider.overrideWith(_FakeSession.new),
        coupleProvider.overrideWith(
          (ref) async => {
            'id': 'couple-1',
            'started_on': null,
            'days_together': null,
            'partner': {'id': 'user-b', 'display_name': 'Blair'},
          },
        ),
        photoPageProvider.overrideWith((ref, before) async => firstPage),
        latestReceivedProvider.overrideWith((ref) async => null),
        imageProvider.overrideWith((ref, path) async => _tinyPng),
      ],
    );
    addTearDown(container.dispose);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: GalleryPage()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('2026-01-04'), findsOneWidget);

    await tester.tap(find.text('Delete own photo'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(api.deleteCalls, 1);
    expect(
      tester
          .widget<TextButton>(
            find.widgetWithText(TextButton, 'Delete own photo'),
          )
          .onPressed,
      isNull,
    );

    // A second tap must not open another confirmation or request.
    await tester.tap(find.text('Delete own photo'), warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(find.text('Delete your photo?'), findsNothing);

    firstPage = {'items': <Object>[], 'next_before': null};
    gate.complete();
    await tester.pumpAndSettle();
    expect(api.deleteCalls, 1);
    expect(find.text('2026-01-04'), findsNothing);
  });
}
