import 'dart:convert';
import 'dart:io';

import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

const _sessionGeneration = MethodChannel(
  'app.dateapp.dateapp/session_generation',
);
const _sessionKey = 'dateapp.session.v1';
const _rotationPendingRecord = 'rotation-pending';
const _configuredOrigin = String.fromEnvironment(
  'API_ORIGIN',
  defaultValue: 'http://10.0.2.2:3000',
);

typedef JsonMap = Map<String, dynamic>;
typedef SignOutResult = ({bool localCleanupConfirmed, bool remoteAcknowledged});

class DateApi {
  DateApi(this._storage, {Dio? client}) : _http = client ?? Dio(_options());

  final FlutterSecureStorage _storage;
  final Dio _http;
  final _usesGenerationFloor =
      Platform.isAndroid ||
      (kDebugMode &&
          debugDefaultTargetPlatformOverride == TargetPlatform.android);
  _Session? _session;
  Future<_Session>? _renewing;
  Future<void> _storageTail = Future<void>.value();
  final _sessionLoss = ValueNotifier<Object?>(null);
  Object _lifetime = Object();
  Object? _signInAttempt;
  // An explicit logout must not restore the old slot in this process, even
  // if neither of the durable cleanup operations succeeds.
  bool _restoreBlocked = false;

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

  Object? get sessionScope => _session == null ? null : _lifetime;

  Listenable get sessionLoss => _sessionLoss;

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
      await _persist(lifetime, session: next);
      _requireSession(lifetime);
      final profile = await me();
      _requireSession(lifetime);
      _restoreBlocked = false;
      return profile;
    } catch (_) {
      if (identical(lifetime, _lifetime)) await _clear(lifetime);
      rethrow;
    }
  }

  Future<JsonMap?> restore() async {
    if (_restoreBlocked) return null;
    final lifetime = _beginSession();
    final (saved, floor) = await _withStorage(() async {
      _requireLifetime(lifetime);
      final saved = await _storage.read(key: _sessionKey);
      final floor = saved != null && _usesGenerationFloor
          ? await _withRotationStorage(lifetime, () => _generation('read'))
          : null;
      return (saved, floor);
    });
    _requireLifetime(lifetime);
    if (saved == null) return null;
    if (saved == _rotationPendingRecord) {
      await _clear(lifetime);
      return null;
    }
    try {
      final session = _Session.fromStorage(saved);
      // A different API instance may still be saving a replacement. Do not
      // delete the slot just because the record we read is below the floor.
      if (floor != null && session.generation != floor) return null;
      _session = session;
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
    } on _SignInRequired {
      return null;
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

  Future<SignOutResult> signOut() async {
    // A pending rotation may already have consumed the old refresh secret.
    final refresh = _renewing == null ? _session?.refresh : null;
    final lifetime = _beginSession();
    _restoreBlocked = true;
    var localCleanupConfirmed = true;
    try {
      await _clear(lifetime, signingOut: true);
    } catch (_) {
      localCleanupConfirmed = false;
    }

    var remoteAcknowledged = false;
    if (refresh != null) {
      try {
        final response = await _http.post<void>(
          '/v1/auth/logout',
          data: {'refresh_token': refresh},
        );
        // An idempotent 204 acknowledges the request, not a particular row.
        remoteAcknowledged = response.statusCode == 204;
      } on DioException {
        // Local logout has already happened; there is no retry queue.
      }
    }
    return (
      localCleanupConfirmed: localCleanupConfirmed,
      remoteAcknowledged: remoteAcknowledged,
    );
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
    // Fence the persisted secret before dispatch so a restart cannot replay it.
    final reserved = await _withRotationStorage(lifetime, () async {
      if (!_usesGenerationFloor) {
        await _persist(lifetime);
        return null;
      }
      return _withStorage(() async {
        _requireLifetime(lifetime);
        return _advanceGeneration(previous.generation);
      });
    });
    _requireLifetime(lifetime);
    var awaitingResponse = true;
    try {
      final response = await _http.post<JsonMap>(
        '/v1/auth/refresh',
        data: {'refresh_token': previous.refresh},
      );
      awaitingResponse = false;
      final next = _Session.fromResponse(response.data!);
      return (await _persist(lifetime, session: next, reserved: reserved))!;
    } catch (error) {
      _requireLifetime(lifetime);
      if (awaitingResponse &&
          error is DioException &&
          _canRetryRotation(error)) {
        // Only this lifetime knows the old secret wasn't consumed. Keep that
        // knowledge in memory even if saving it for a later restore fails.
        final retryable = reserved == null
            ? previous
            : previous.atGeneration(reserved);
        _session = retryable;
        await _withRotationStorage(
          lifetime,
          () => _persist(lifetime, session: retryable, reserved: reserved),
        );
        _requireLifetime(lifetime);
        rethrow;
      }
      final cleanup = _clear(lifetime);
      _sessionLoss.value = lifetime;
      try {
        await cleanup;
      } catch (_) {
        if (reserved == null) rethrow;
        _requireLifetime(lifetime);
        // The committed floor already excludes the old record on Android.
      }
      throw const _SignInRequired();
    }
  }

  static Future<int> _generation(String method, [int? expected]) async {
    final value = await _sessionGeneration.invokeMethod<Object?>(
      method,
      expected,
    );
    if (value is! int || value < 0) throw const _RotationStorageError();
    return value;
  }

  static Future<int> _advanceGeneration(int current) async {
    final next = await _generation('advance', current);
    if (next - 1 != current) throw const _RotationStorageError();
    return next;
  }

  Future<T> _withRotationStorage<T>(
    Object lifetime,
    Future<T> Function() action,
  ) async {
    try {
      return await action();
    } catch (_, stack) {
      _requireLifetime(lifetime);
      Error.throwWithStackTrace(const _RotationStorageError(), stack);
    }
  }

  static bool _canRetryRotation(DioException error) =>
      error.response?.statusCode == 429 ||
      error.type == DioExceptionType.connectionTimeout ||
      // The native Dio adapter also reports a closed response as a
      // connectionError, but wraps it in HttpException, not SocketException.
      (error.type == DioExceptionType.connectionError &&
          error.error is SocketException);

  Object _beginSession() {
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
    if (_session == null) throw StateError('No active session.');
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

  Future<_Session?> _persist(
    Object lifetime, {
    _Session? session,
    int? reserved,
  }) => _withStorage(() async {
    _requireLifetime(lifetime);
    final saved = session != null && _usesGenerationFloor
        ? session.atGeneration(reserved ?? await _generation('read'))
        : session;
    _requireLifetime(lifetime);
    await _writeSessionRecord(saved);
    _requireLifetime(lifetime);
    if (saved != null) _session = saved;
    return saved;
  });

  Future<void> _writeSessionRecord(_Session? session) => _storage.write(
    key: _sessionKey,
    value: session?.serialize() ?? _rotationPendingRecord,
  );

  Future<void> _clear(Object lifetime, {bool signingOut = false}) {
    _requireLifetime(lifetime);
    _session = null;
    // Fence a native write that has already been dispatched, without waiting
    // for it. Its generation was set before this logout ended its lifetime.
    final fence = signingOut && _usesGenerationFloor
        ? _generation('read')
              .then(_advanceGeneration)
              .then((_) => true, onError: (Object _) => false)
        : null;
    return _withStorage(() async {
      if (!signingOut) _requireLifetime(lifetime);
      // Explicit logout owns this slot in the queue even if a login starts.
      final fenced = fence == null ? null : await fence;
      try {
        await _storage.delete(key: _sessionKey);
      } catch (_) {
        if (signingOut && fenced != true) await _writeSessionRecord(null);
        rethrow;
      }
      if (fenced == false) {
        // A delete acknowledgement does not replace the Android generation
        // fence. Leave a token-free record if the secure-store write succeeds.
        await _writeSessionRecord(null);
        throw const _RotationStorageError();
      }
      if (!signingOut) {
        _requireLifetime(lifetime);
        _session = null;
      }
    });
  }
}

class _SignInRequired implements Exception {
  const _SignInRequired();
}

class _RotationStorageError implements Exception {
  const _RotationStorageError();
}

class _Session {
  const _Session(
    this.access,
    this.refresh,
    this.validUntil, {
    this.generation = 0,
    this._storedRecord,
  });

  factory _Session.fromResponse(JsonMap data) => _Session(
    data['access_token'] as String,
    data['refresh_token'] as String,
    DateTime.now().add(Duration(seconds: data['expires_in'] as int)),
  );

  factory _Session.fromStorage(String record) {
    final data = jsonDecode(record) as JsonMap;
    final generation = data.containsKey('generation') ? data['generation'] : 0;
    if (generation is! int || generation < 0) {
      throw const FormatException('Invalid session generation');
    }
    return _Session(
      data['access'] as String,
      data['refresh'] as String,
      DateTime.parse(data['valid_until'] as String),
      generation: generation,
      storedRecord: record,
    );
  }

  final String access;
  final String refresh;
  final DateTime validUntil;
  final int generation;
  final String? _storedRecord;

  _Session atGeneration(int value) => value == generation
      ? this
      : _Session(access, refresh, validUntil, generation: value);

  String serialize() =>
      _storedRecord ??
      jsonEncode({
        'access': access,
        'refresh': refresh,
        'valid_until': validUntil.toIso8601String(),
        if (generation != 0) 'generation': generation,
      });
}

String safeError(Object error) {
  if (error is _SignInRequired) return 'Your session ended. Sign in again.';
  if (error is _RotationStorageError) {
    return 'Could not save your session on this device. Try again.';
  }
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
