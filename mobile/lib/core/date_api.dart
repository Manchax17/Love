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
  Future<void> _storageTail = Future<void>.value();
  Object _lifetime = Object();
  Object? _signInAttempt;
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

  Object? get sessionScope => _closing || _session == null ? null : _lifetime;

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
    if (_closing) throw StateError('Sign-out is already in progress.');
    final attempt = _signInAttempt = Object();
    final response = await _http.post<JsonMap>(
      '/v1/auth/login',
      data: {'email': email, 'password': password},
    );
    if (!identical(attempt, _signInAttempt)) {
      throw StateError('Session changed.');
    }
    final next = _Session.fromResponse(response.data!);
    final lifetime = _beginSession();
    try {
      await _save(next, lifetime);
      _requireSession(lifetime);
      final profile = await me();
      _requireSession(lifetime);
      return profile;
    } catch (_) {
      if (!_closing && identical(lifetime, _lifetime)) await _clear(lifetime);
      rethrow;
    }
  }

  Future<JsonMap?> restore() async {
    final lifetime = _beginSession();
    final saved = await _withStorage(() => _storage.read(key: _sessionKey));
    _requireLifetime(lifetime);
    if (saved == null) return null;
    try {
      final data = jsonDecode(saved);
      _session = _Session.fromStorage(data as JsonMap);
    } on FormatException {
      await _clear(lifetime);
      return null;
    } on TypeError {
      await _clear(lifetime);
      return null;
    }
    try {
      final profile = await me();
      _requireSession(lifetime);
      return profile;
    } on DioException catch (error) {
      if (error.response?.statusCode != 401) rethrow;
      await _clear(lifetime);
      return null;
    }
  }

  Future<JsonMap> me() async => (await request<JsonMap>('/v1/me')).data!;

  Future<String> accessToken() => _accessToken(_lifetime);

  Future<String> _accessToken(Object lifetime) async {
    _requireSession(lifetime);
    final current = _session!;
    final expiresSoon = !current.validUntil.isAfter(
      DateTime.now().add(const Duration(seconds: 5)),
    );
    final usable = expiresSoon ? await _renew(lifetime) : current;
    _requireSession(lifetime);
    return usable.access;
  }

  Future<Response<T>> request<T>(
    String path, {
    String method = 'GET',
    Object? data,
    String? contentType,
    ResponseType? responseType,
  }) async {
    final lifetime = _lifetime;
    Future<Response<T>> send(String token) async {
      _requireSession(lifetime);
      try {
        final response = await _http.request<T>(
          path,
          data: data,
          options: Options(
            method: method,
            contentType: contentType,
            responseType: responseType,
            headers: {'Authorization': 'Bearer $token'},
          ),
        );
        _requireSession(lifetime);
        return response;
      } on DioException {
        _requireSession(lifetime);
        rethrow;
      }
    }

    final token = await _accessToken(lifetime);
    try {
      return await send(token);
    } on DioException catch (error) {
      _requireSession(lifetime);
      if (error.response?.statusCode != 401) rethrow;
      // Private routes authorize before mutation. Retry only in this session.
      if (_session!.access == token) await _renew(lifetime);
      return await send(await _accessToken(lifetime));
    }
  }

  Future<void> signOut() async {
    if (_closing) throw StateError('Sign-out is already in progress.');
    final lifetime = _lifetime;
    _signInAttempt = null;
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
      await _clear(lifetime);
      _lifetime = Object();
    } finally {
      _closing = false;
    }
  }

  Future<_Session> _renew(Object lifetime) async {
    _requireSession(lifetime);
    if (_renewing case final pending?) return pending;
    final attempt = _rotate(_session!, lifetime);
    _renewing = attempt;
    try {
      return await attempt;
    } finally {
      if (identical(_renewing, attempt)) _renewing = null;
    }
  }

  Future<_Session> _rotate(_Session previous, Object lifetime) async {
    try {
      final response = await _http.post<JsonMap>(
        '/v1/auth/refresh',
        data: {'refresh_token': previous.refresh},
      );
      final next = _Session.fromResponse(response.data!);
      await _save(next, lifetime);
      return next;
    } on DioException catch (error) {
      _requireLifetime(lifetime);
      if (error.response?.statusCode == 401) await _clear(lifetime);
      rethrow;
    }
  }

  Object _beginSession() {
    if (_closing) throw StateError('Sign-out is already in progress.');
    _signInAttempt = null;
    _session = null;
    _renewing = null;
    return _lifetime = Object();
  }

  void _requireLifetime(Object lifetime) {
    if (!identical(lifetime, _lifetime)) throw StateError('Session changed.');
  }

  void _requireSession(Object lifetime) {
    _requireLifetime(lifetime);
    if (_closing || _session == null) throw StateError('No active session.');
  }

  // Native secure storage operations cannot be cancelled once dispatched.
  Future<T> _withStorage<T>(Future<T> Function() action) {
    final result = _storageTail.then((_) => action());
    _storageTail = result.then<void>(
      (_) {},
      onError: (Object _, StackTrace _) {},
    );
    return result;
  }

  Future<void> _save(_Session value, Object lifetime) => _withStorage(() async {
    _requireLifetime(lifetime);
    await _storage.write(key: _sessionKey, value: jsonEncode(value.toJson()));
    _requireLifetime(lifetime);
    _session = value;
  });

  Future<void> _clear(Object lifetime) {
    _requireLifetime(lifetime);
    _session = null;
    return _withStorage(() async {
      _requireLifetime(lifetime);
      await _storage.delete(key: _sessionKey);
      _requireLifetime(lifetime);
      _session = null;
    });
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
