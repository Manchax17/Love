import 'dart:convert';

import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

const _sessionKey = 'dateapp.session.v1';
const _configuredOrigin = String.fromEnvironment(
  'API_ORIGIN',
  defaultValue: 'http://10.0.2.2:3000',
);

typedef JsonMap = Map<String, dynamic>;

class DateApi {
  DateApi(this._storage, {Dio? client}) : _http = client ?? Dio(_options());

  final FlutterSecureStorage _storage;
  final Dio _http;
  _Session? _session;
  Future<_Session>? _renewing;
  bool _closing = false;

  static BaseOptions _options() {
    final origin = Uri.tryParse(_configuredOrigin);
    if (origin == null ||
        origin.host.isEmpty ||
        origin.userInfo.isNotEmpty ||
        (origin.path.isNotEmpty && origin.path != '/') ||
        origin.hasQuery ||
        origin.hasFragment ||
        (origin.scheme != 'https' &&
            !(kDebugMode && origin.scheme == 'http'))) {
      throw StateError('Set API_ORIGIN to a valid HTTPS origin.');
    }
    return BaseOptions(
      baseUrl: origin.origin,
      connectTimeout: const Duration(seconds: 8),
      receiveTimeout: const Duration(seconds: 12),
      followRedirects: false,
    );
  }

  Uri get origin => Uri.parse(_http.options.baseUrl);

  Future<void> register({
    required String email,
    required String password,
    required String confirmation,
    required String displayName,
  }) async {
    await _http.post<void>(
      '/v1/auth/register',
      data: {
        'email': email,
        'password': password,
        'password_confirmation': confirmation,
        'display_name': displayName,
      },
    );
  }

  Future<JsonMap> signIn(String email, String password) async {
    final response = await _http.post<JsonMap>(
      '/v1/auth/login',
      data: {'email': email, 'password': password},
    );
    await _save(_Session.fromResponse(response.data!));
    return await me();
  }

  Future<JsonMap?> restore() async {
    final saved = await _storage.read(key: _sessionKey);
    if (saved == null) return null;
    try {
      final data = jsonDecode(saved);
      _session = _Session.fromStorage(data as JsonMap);
    } on FormatException {
      await _clear();
      return null;
    } on TypeError {
      await _clear();
      return null;
    }
    try {
      return await me();
    } on DioException catch (error) {
      if (error.response?.statusCode != 401) rethrow;
      await _clear();
      return null;
    }
  }

  Future<JsonMap> me() async => (await request<JsonMap>('/v1/me')).data!;

  Future<String> accessToken() async {
    final current = _session;
    if (current == null || _closing) throw StateError('No active session.');
    final expiresSoon = !current.validUntil.isAfter(
      DateTime.now().add(const Duration(seconds: 5)),
    );
    return (expiresSoon ? await _renew() : current).access;
  }

  Future<Response<T>> request<T>(
    String path, {
    String method = 'GET',
    Object? data,
    String? contentType,
    ResponseType? responseType,
  }) async {
    Future<Response<T>> send(String token) => _http.request<T>(
      path,
      data: data,
      options: Options(
        method: method,
        contentType: contentType,
        responseType: responseType,
        headers: {'Authorization': 'Bearer $token'},
      ),
    );
    final token = await accessToken();
    try {
      return await send(token);
    } on DioException catch (error) {
      if (error.response?.statusCode != 401 || _closing || _session == null) {
        rethrow;
      }
      // Private routes authorize before mutation. Retry once after rotation.
      if (_session!.access == token) await _renew();
      return await send(await accessToken());
    }
  }

  Future<void> signOut() async {
    _closing = true;
    try {
      await _renewing;
      final current = _session;
      if (current != null) {
        await _http.post<void>(
          '/v1/auth/logout',
          data: {'refresh_token': current.refresh},
        );
      }
      await _clear();
    } finally {
      _closing = false;
    }
  }

  Future<_Session> _renew() async {
    if (_renewing case final pending?) return pending;
    final input = _session;
    if (input == null || _closing) throw StateError('No active session.');
    final attempt = _rotate(input);
    _renewing = attempt;
    try {
      return await attempt;
    } finally {
      _renewing = null;
    }
  }

  Future<_Session> _rotate(_Session previous) async {
    try {
      final response = await _http.post<JsonMap>(
        '/v1/auth/refresh',
        data: {'refresh_token': previous.refresh},
      );
      final next = _Session.fromResponse(response.data!);
      await _save(next);
      return next;
    } on DioException catch (error) {
      if (error.response?.statusCode == 401) await _clear();
      rethrow;
    }
  }

  Future<void> _save(_Session value) async {
    await _storage.write(key: _sessionKey, value: jsonEncode(value.toJson()));
    _session = value;
  }

  Future<void> _clear() async {
    _session = null;
    await _storage.delete(key: _sessionKey);
  }
}

class _Session {
  const _Session(this.access, this.refresh, this.validUntil);

  factory _Session.fromResponse(JsonMap data) => _Session(
    data['access_token'] as String,
    data['refresh_token'] as String,
    DateTime.now().add(Duration(seconds: data['expires_in'] as int)),
  );

  factory _Session.fromStorage(JsonMap data) => _Session(
    data['access'] as String,
    data['refresh'] as String,
    DateTime.parse(data['valid_until'] as String),
  );

  final String access;
  final String refresh;
  final DateTime validUntil;

  JsonMap toJson() => {
    'access': access,
    'refresh': refresh,
    'valid_until': validUntil.toIso8601String(),
  };
}

String safeError(Object error) {
  if (error is DioException) {
    return switch (error.response?.statusCode) {
      401 => 'Check your credentials or sign in again.',
      403 => 'You do not have permission to do that.',
      404 => 'This item is no longer available.',
      409 => 'That request conflicts with the current state.',
      413 => 'Choose a photo under 8 MB.',
      415 => 'Choose a JPEG or PNG photo.',
      422 => 'Check the details and try again.',
      429 => 'Too many attempts. Wait a minute and try again.',
      null => 'Could not reach DateAPP. Check your connection and try again.',
      _ => 'DateAPP could not complete that request. Try again.',
    };
  }
  return 'DateAPP could not complete that request. Try again.';
}
