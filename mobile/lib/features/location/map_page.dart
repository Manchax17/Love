import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:geolocator/geolocator.dart';
import 'package:go_router/go_router.dart';
import 'package:maplibre_gl/maplibre_gl.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/date_api.dart';
import '../../core/session.dart';
import 'location_state.dart';

final _offlineStyle = FutureProvider<String>((ref) async {
  final land = jsonDecode(await rootBundle.loadString('assets/land.geojson'));
  return jsonEncode({
    'version': 8,
    'sources': {
      'land': {'type': 'geojson', 'data': land},
    },
    'layers': [
      {
        'id': 'water',
        'type': 'background',
        'paint': {'background-color': '#BFD7DA'},
      },
      {
        'id': 'land',
        'type': 'fill',
        'source': 'land',
        'paint': {'fill-color': '#F2E2CB', 'fill-outline-color': '#B39C83'},
      },
    ],
  });
});

class MapPage extends ConsumerWidget {
  const MapPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final sharing = ref.watch(locationProvider);
    return Scaffold(
      appBar: AppBar(
        title: const Text('Our map'),
        actions: [
          IconButton(
            tooltip: 'Privacy settings',
            onPressed: () => context.push('/privacy'),
            icon: const Icon(Icons.lock_outline),
          ),
        ],
      ),
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(AlbumStyle.frame),
          children: [
            const SharingControl(),
            const SizedBox(height: AlbumStyle.gap),
            sharing.when(
              skipLoadingOnRefresh: false,
              loading: () => const LinearProgressIndicator(
                semanticsLabel: 'Checking location sharing',
              ),
              error: (error, _) => Column(
                children: [
                  Text(safeError(error)),
                  OutlinedButton(
                    onPressed: () => ref.invalidate(locationProvider),
                    child: const Text('Retry'),
                  ),
                ],
              ),
              data: (state) {
                if (state == null) {
                  return const Text(
                    'Link your accounts before sharing a location.',
                  );
                }
                final own = state.own;
                final partner = state.partner;
                if (own == null && partner == null) {
                  return Text(
                    state.partnerEnabled
                        ? 'Your partner is sharing, but no fresh position is available.'
                        : 'No fresh positions to show. Your partner is not sharing.',
                  );
                }
                final distance = state.distanceMeters;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SizedBox(
                      height: 330,
                      child: ClipRRect(
                        borderRadius: BorderRadius.circular(AlbumStyle.radius),
                        child: _OfflineMap(own: own, partner: partner),
                      ),
                    ),
                    const SizedBox(height: AlbumStyle.gap),
                    if (own != null)
                      Text('You · ${_localTime(context, own.updatedAt)}'),
                    if (partner != null)
                      Text(
                        'Partner · ${_localTime(context, partner.updatedAt)}',
                      ),
                    if (distance != null)
                      Text(
                        distance < 1000
                            ? '${distance.round()} m apart'
                            : '${(distance / 1000).toStringAsFixed(1)} km apart',
                      ),
                    const SizedBox(height: 8),
                    const Text(
                      'Straight-line distance. Offline base map: Natural Earth.',
                    ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }

  String _localTime(BuildContext context, DateTime utc) =>
      MaterialLocalizations.of(context)
          .formatTimeOfDay(TimeOfDay.fromDateTime(utc.toLocal()));
}

class PrivacyPage extends StatelessWidget {
  const PrivacyPage({super.key});
  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Privacy')),
    body: const SafeArea(
      child: Padding(
        padding: EdgeInsets.all(AlbumStyle.frame),
        child: SharingControl(),
      ),
    ),
  );
}

class SharingControl extends ConsumerStatefulWidget {
  const SharingControl({super.key});
  @override
  ConsumerState<SharingControl> createState() => _SharingControlState();
}

class _SharingControlState extends ConsumerState<SharingControl> {
  bool _busy = false;
  String? _problem;

  Future<void> _change(bool enabled) async {
    if (_busy) return;
    final user = ref.read(sessionProvider).value?['id'] as String?;
    if (user == null) return;
    setState(() {
      _busy = true;
      _problem = null;
    });
    final block = ref.read(locationBlockProvider);
    try {
      if (enabled) {
        final yes = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Share your location?'),
            content: const Text(
              'While DateAPP is on screen, your current partner can see your latest fix. No location history is kept. You can turn sharing off at any time.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const Text('Not now'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const Text('Continue'),
              ),
            ],
          ),
        );
        if (yes != true || !mounted) return;
        var permission = await Geolocator.checkPermission();
        if (permission == LocationPermission.denied) {
          permission = await Geolocator.requestPermission();
        }
        if (!mounted) return;
        if (permission != LocationPermission.whileInUse &&
            permission != LocationPermission.always) {
          setState(
            () => _problem = 'Location permission is off. You can grant it in system settings.',
          );
          return;
        }
        if (!await Geolocator.isLocationServiceEnabled()) {
          if (mounted) {
            setState(
              () => _problem = 'Turn on location services before sharing.',
            );
          }
          return;
        }
      } else {
        block.value = true;
        await locationStorage.write(key: locationPauseKey(user), value: 'true');
      }
      if (!mounted) return;
      await ref
          .read(apiProvider)
          .request<void>(
            '/v1/location/preference',
            method: 'PUT',
            data: {'enabled': enabled},
          );
      if (enabled) await locationStorage.delete(key: locationPauseKey(user));
      if (mounted) {
        block.value = !enabled;
        ref.invalidate(locationProvider);
      }
    } catch (error) {
      if (mounted) {
        setState(
          () => _problem = enabled ? safeError(error) : 'This phone stopped sending. Could not confirm the server turned sharing off; retry.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final sharing = ref.watch(locationProvider);
    final state = sharing.value;
    final block = ref.watch(locationBlockProvider);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ValueListenableBuilder<bool>(
          valueListenable: block,
          builder: (context, blocked, _) => Column(
            children: [
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Share my location'),
                subtitle: const Text(
                  'Only in the foreground. Your last fix expires.',
                ),
                value: state?.enabled == true && !blocked,
                onChanged: state == null || _busy ? null : _change,
              ),
              if (state?.enabled == true && blocked)
                TextButton(
                  onPressed: _busy ? null : () => _change(false),
                  child: const Text('Turn off sharing on the server'),
                ),
            ],
          ),
        ),
        if (_problem case final error?)
          Semantics(liveRegion: true, child: Text(error)),
        ValueListenableBuilder<String?>(
          valueListenable: ref.watch(locationProblemProvider),
          builder: (context, status, _) =>
              status == null || state?.enabled != true
              ? const SizedBox.shrink()
              : Semantics(liveRegion: true, child: Text(status)),
        ),
      ],
    );
  }
}

class _OfflineMap extends ConsumerStatefulWidget {
  const _OfflineMap({this.own, this.partner});
  final LocationPoint? own;
  final LocationPoint? partner;
  @override
  ConsumerState<_OfflineMap> createState() => _OfflineMapState();
}

class _OfflineMapState extends ConsumerState<_OfflineMap> {
  MapLibreMapController? _map;
  bool _ready = false;
  bool _first = true;
  Future<void> _paintJob = Future.value();

  @override
  void didUpdateWidget(covariant _OfflineMap oldWidget) {
    super.didUpdateWidget(oldWidget);
    _schedule();
  }

  void _schedule() {
    _paintJob = _paintJob.then((_) => _paint());
  }

  Future<void> _paint() async {
    final map = _map;
    if (!_ready || map == null || !mounted) return;
    final own = widget.own;
    final partner = widget.partner;
    final points = <CircleOptions>[
      if (own != null)
        CircleOptions(
          geometry: LatLng(own.latitude, own.longitude),
          circleRadius: 9,
          circleColor: '#97463D',
          circleStrokeWidth: 3,
          circleStrokeColor: '#FFFFFF',
        ),
      if (partner != null)
        CircleOptions(
          geometry: LatLng(partner.latitude, partner.longitude),
          circleRadius: 9,
          circleColor: '#533B71',
          circleStrokeWidth: 3,
          circleStrokeColor: '#FFFFFF',
        ),
    ];
    try {
      await map.clearCircles();
      if (!mounted || points.isEmpty) return;
      await map.addCircles(points);
      if (!_first || !mounted) return;
      _first = false;
      final a = points.first.geometry!;
      final b = points.last.geometry!;
      if ((a.latitude - b.latitude).abs() + (a.longitude - b.longitude).abs() <
          0.00001) {
        await map.animateCamera(CameraUpdate.newLatLngZoom(a, 12));
      } else {
        await map.animateCamera(
          CameraUpdate.newLatLngBounds(
            LatLngBounds(
              southwest: LatLng(
                math.min(a.latitude, b.latitude),
                math.min(a.longitude, b.longitude),
              ),
              northeast: LatLng(
                math.max(a.latitude, b.latitude),
                math.max(a.longitude, b.longitude),
              ),
            ),
            left: 40,
            top: 40,
            right: 40,
            bottom: 40,
          ),
        );
      }
    } catch (_) {
      if (mounted) setState(() => _ready = false);
    }
  }

  @override
  Widget build(BuildContext context) => ref
      .watch(_offlineStyle)
      .when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (_, _) => const Center(child: Text('Map is unavailable.')),
        data: (style) => MapLibreMap(
          styleString: style,
          initialCameraPosition: const CameraPosition(
            target: LatLng(0, 0),
            zoom: 1,
          ),
          myLocationEnabled: false,
          onMapCreated: (controller) => _map = controller,
          onStyleLoadedCallback: () {
            _ready = true;
            _schedule();
          },
        ),
      );
}
