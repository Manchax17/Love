import 'dart:async';

import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import '../../core/date_api.dart';
import '../../core/session.dart';

final locationProvider = FutureProvider.autoDispose<LocationState?>((
  ref,
) async {
  if (ref.watch(sessionProvider).value == null) return null;
  final api = ref.watch(apiProvider);
  Timer? expiry;
  var disposed = false;
  ref.onDispose(() {
    disposed = true;
    expiry?.cancel();
  });
  try {
    final reply = (await api.request<JsonMap>('/v1/location')).data!;
    final state = LocationState(reply);
    final next = [
      state.own,
      state.partner,
    ].nonNulls.map((p) => p.expiresAt).toList()..sort();
    if (next.isNotEmpty && !disposed) {
      expiry = Timer(next.first.difference(DateTime.now()), ref.invalidateSelf);
    }
    return state;
  } on DioException catch (error) {
    if (error.response?.statusCode == 404) return null;
    rethrow;
  }
});

class LocationState {
  LocationState(JsonMap data)
    : enabled = data['enabled'] as bool,
      partnerEnabled = data['partner_enabled'] as bool,
      own = LocationPoint.parse(data['own']),
      partner = LocationPoint.parse(data['partner']),
      distanceMeters = (data['distance_m'] as num?)?.toDouble();

  final bool enabled;
  final bool partnerEnabled;
  final LocationPoint? own;
  final LocationPoint? partner;
  final double? distanceMeters;
}

class LocationPoint {
  const LocationPoint(
    this.latitude,
    this.longitude,
    this.updatedAt,
    this.expiresAt,
  );

  static LocationPoint? parse(Object? value) {
    if (value is! JsonMap) return null;
    final expiresAt = DateTime.parse(value['expires_at'] as String);
    if (!expiresAt.isAfter(DateTime.now())) return null;
    return LocationPoint(
      (value['latitude'] as num).toDouble(),
      (value['longitude'] as num).toDouble(),
      DateTime.parse(value['updated_at'] as String),
      expiresAt,
    );
  }

  final double latitude;
  final double longitude;
  final DateTime updatedAt;
  final DateTime expiresAt;
}

const locationFixMaxAge = Duration(seconds: 60);
const locationFixClockLead = Duration(seconds: 5);
const locationSendInterval = Duration(seconds: 10);

/// Accepts only fresh, strictly newer fixes and avoids parallel upload bursts.
class LocationFixGate {
  DateTime? _lastCapturedAt;
  DateTime? _lastAttemptAt;

  bool shouldSend(DateTime capturedAt, DateTime now) {
    if (capturedAt.isAfter(now.add(locationFixClockLead))) return false;
    if (now.difference(capturedAt) > locationFixMaxAge) return false;
    if (_lastCapturedAt case final previous?
        when !capturedAt.isAfter(previous)) {
      return false;
    }
    if (_lastAttemptAt case final previous?
        when now.difference(previous) < locationSendInterval) {
      return false;
    }
    _lastCapturedAt = capturedAt;
    _lastAttemptAt = now;
    return true;
  }

  void reset() {
    _lastCapturedAt = null;
    _lastAttemptAt = null;
  }
}

final locationBlockProvider = Provider<ValueNotifier<bool>>((ref) {
  final notifier = ValueNotifier(true);
  ref.onDispose(notifier.dispose);
  return notifier;
});

String locationPauseKey(String user) => 'dateapp.pause_location.$user';

const locationStorage = FlutterSecureStorage();

final locationProblemProvider = Provider<ValueNotifier<String?>>((ref) {
  final notifier = ValueNotifier<String?>(null);
  ref.onDispose(notifier.dispose);
  return notifier;
});
