import 'dart:async';
import 'dart:convert';

import 'package:dio/dio.dart';
import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:geolocator/geolocator.dart';
import 'package:material_ui/material_ui.dart';
import 'package:web_socket_channel/io.dart';

import '../../core/date_api.dart';
import '../../core/session.dart';
import '../couple/couple_page.dart';
import '../photos/photos.dart';
import 'location_state.dart';

abstract interface class EventSocket {
  Stream<dynamic> get stream;
  Future<void> get ready;
  Future<void> close();
}

typedef EventSocketConnector = Future<EventSocket> Function(
  Uri uri,
  Map<String, String> headers,
);

class _WebSocketAdapter implements EventSocket {
  _WebSocketAdapter(this._channel);
  final IOWebSocketChannel _channel;

  @override
  Stream<dynamic> get stream => _channel.stream;

  @override
  Future<void> get ready => _channel.ready;

  @override
  Future<void> close() => _channel.sink.close();
}

Future<EventSocket> connectEventSocket(
  Uri uri,
  Map<String, String> headers,
) async => _WebSocketAdapter(
  IOWebSocketChannel.connect(
    uri,
    headers: headers,
    connectTimeout: const Duration(seconds: 8),
  ),
);

class ForegroundSync extends ConsumerStatefulWidget {
  const ForegroundSync({
    super.key,
    required this.child,
    this.connectSocket = connectEventSocket,
  });
  final Widget child;
  final EventSocketConnector connectSocket;

  @override
  ConsumerState<ForegroundSync> createState() => _ForegroundSyncState();
}

class _ForegroundSyncState extends ConsumerState<ForegroundSync>
    with WidgetsBindingObserver {
  EventSocket? _socket;
  StreamSubscription<Position>? _position;
  Timer? _reconnect;
  String? _user;
  Object? _accountScope;
  bool _active = false;
  bool _locating = false;
  bool _sending = false;
  final _fixGate = LocationFixGate();
  int _socketEpoch = 0;
  int _locationEpoch = 0;
  late final ValueNotifier<bool> _blocked;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _blocked = ref.read(locationBlockProvider)..addListener(_syncLocation);
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    _active = lifecycle == null || lifecycle == AppLifecycleState.resumed;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _account(ref.read(sessionProvider).value?['id'] as String?);
    });
  }

  void _account(String? next) {
    final scope = next == null ? null : ref.read(apiProvider).sessionScope;
    if (_user == next && identical(_accountScope, scope)) return;
    _stopSocket();
    _stopPosition();
    _user = next;
    _accountScope = scope;
    _sending = false;
    _fixGate.reset();
    _problem(null);
    ScaffoldMessenger.maybeOf(context)?.clearSnackBars();
    _blocked.value = true;
    if (next != null && scope != null) {
      unawaited(_readBlock(next, scope));
      if (_active) unawaited(_connect());
    }
  }

  Future<void> _readBlock(String user, Object scope) async {
    bool current() =>
        mounted && identical(ref.read(apiProvider).sessionScope, scope);
    try {
      final stored = await locationStorage.read(key: locationPauseKey(user));
      if (current()) _blocked.value = stored == 'true';
    } catch (_) {
      if (current()) {
        _problem(
          'Location is paused: could not verify local privacy settings.',
        );
      }
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final active = state == AppLifecycleState.resumed;
    if (_active == active) return;
    _active = active;
    if (active && _user != null) {
      _invalidate('all');
      unawaited(_connect());
      _syncLocation();
    } else {
      _stopSocket();
      _stopPosition();
    }
  }

  void _invalidate(String target) {
    if (target == 'photos' && _active) {
      ScaffoldMessenger.maybeOf(context)?.showSnackBar(
        const SnackBar(content: Text('The shared gallery was updated.')),
      );
    }
    if (target == 'couple' || target == 'all') ref.invalidate(coupleProvider);
    if (target == 'location' || target == 'couple' || target == 'all') {
      ref.invalidate(locationProvider);
    }
    if (target == 'photos' || target == 'couple' || target == 'all') {
      ref.invalidate(photoPageProvider);
      ref.invalidate(latestReceivedProvider);
      if (target != 'photos') ref.invalidate(imageProvider);
    }
  }

  Future<void> _connect() async {
    if (!_active || _user == null || _socket != null) return;
    final api = ref.read(apiProvider);
    final scope = _accountScope;
    if (scope == null || !identical(scope, api.sessionScope)) return;
    final epoch = ++_socketEpoch;
    bool current() =>
        mounted && epoch == _socketEpoch && identical(scope, api.sessionScope);
    try {
      final token = await api.accessToken();
      if (!current()) return;
      final uri = api.origin.replace(
        scheme: api.origin.scheme == 'https' ? 'wss' : 'ws',
        path: '/v1/events',
      );
      final channel = await widget.connectSocket(uri, {
        'Authorization': 'Bearer $token',
      });
      if (!current()) {
        unawaited(channel.close().then<void>((_) {}, onError: (Object _) {}));
        return;
      }
      _socket = channel;
      channel.stream.listen(
        (event) {
          if (!current() || event is! String) return;
          try {
            final data = jsonDecode(event);
            if (data is JsonMap &&
                data['type'] == 'invalidate' &&
                data['resource'] is String) {
              _invalidate(data['resource'] as String);
            }
          } on FormatException {
            return;
          }
        },
        onDone: () => _lost(epoch),
        onError: (Object _) => _lost(epoch),
      );
      await channel.ready;
    } catch (_) {
      _lost(epoch);
    }
  }

  void _lost(int epoch) {
    if (!mounted || epoch != _socketEpoch) return;
    _stopSocket();
    if (_active && _user != null) {
      _reconnect = Timer(
        const Duration(seconds: 5),
        () => unawaited(_connect()),
      );
    }
  }

  void _stopSocket() {
    _socketEpoch++;
    _reconnect?.cancel();
    final channel = _socket;
    _socket = null;
    if (channel != null) {
      unawaited(channel.close().then<void>((_) {}, onError: (Object _) {}));
    }
  }

  void _problem(String? message) {
    ref.read(locationProblemProvider).value = message;
  }

  void _syncLocation() {
    if (!mounted) return;
    final state = ref.read(locationProvider).value;
    if (!_active || _user == null || _blocked.value || state?.enabled != true) {
      _stopPosition();
      return;
    }
    if (_position == null && !_locating) unawaited(_startPosition());
  }

  Future<void> _startPosition() async {
    final epoch = ++_locationEpoch;
    _locating = true;
    try {
      final permission = await Geolocator.checkPermission();
      final service = await Geolocator.isLocationServiceEnabled();
      if (!mounted || epoch != _locationEpoch) return;
      if (!service ||
          (permission != LocationPermission.whileInUse &&
              permission != LocationPermission.always)) {
        _problem(
          'No new position is being sent. Check location permissions and services.',
        );
        return;
      }
      // The OS still enforces foreground permission; no Google Location Accuracy opt-in is needed.
      final settings = defaultTargetPlatform == TargetPlatform.android
          ? AndroidSettings(
              forceLocationManager: true,
              accuracy: LocationAccuracy.high,
            )
          : const LocationSettings(accuracy: LocationAccuracy.medium);
      _position = Geolocator.getPositionStream(locationSettings: settings)
          .listen(
            (position) => unawaited(_sendPosition(position, epoch)),
            onError: (Object _) {
              if (mounted && epoch == _locationEpoch) {
                _problem('No fresh location fix is available.');
              }
            },
          );
    } catch (_) {
      if (mounted && epoch == _locationEpoch) {
        _problem('This device could not start location sharing.');
      }
    } finally {
      if (epoch == _locationEpoch) _locating = false;
    }
  }

  Future<void> _sendPosition(Position position, int epoch) async {
    if (!mounted ||
        !_active ||
        _blocked.value ||
        _sending ||
        epoch != _locationEpoch) {
      return;
    }
    if (!_fixGate.shouldSend(position.timestamp, DateTime.now())) return;
    final scope = _accountScope;
    _sending = true;
    try {
      await ref
          .read(apiProvider)
          .request<void>(
            '/v1/location',
            method: 'PUT',
            data: {
              'latitude': position.latitude,
              'longitude': position.longitude,
            },
          );
      if (mounted && epoch == _locationEpoch) {
        _problem(null);
        ref.invalidate(locationProvider);
      }
    } on DioException catch (error) {
      if (mounted && epoch == _locationEpoch) {
        if ({401, 404, 409}.contains(error.response?.statusCode)) {
          _stopPosition();
        }
        _problem('Your last fix was not shared.');
      }
    } catch (_) {
      if (mounted && epoch == _locationEpoch) {
        _problem('Your last fix was not shared.');
      }
    } finally {
      if (identical(scope, _accountScope)) _sending = false;
    }
  }

  void _stopPosition() {
    _locationEpoch++;
    _locating = false;
    _fixGate.reset();
    final position = _position;
    _position = null;
    if (position != null) unawaited(position.cancel());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _blocked.removeListener(_syncLocation);
    _stopSocket();
    _stopPosition();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(
      sessionProvider,
      (_, value) => _account(value.value?['id'] as String?),
    );
    ref.listen(locationProvider, (_, value) {
      if (!value.isLoading) _syncLocation();
    });
    return widget.child;
  }
}
