import 'package:dio/dio.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/date_api.dart';
import '../../core/session.dart';
import '../photos/photos.dart';
import '../location/location_state.dart';

final coupleProvider = FutureProvider.autoDispose<JsonMap?>((ref) async {
  if (ref.watch(sessionProvider).value == null) return null;
  try {
    return (await ref.watch(apiProvider).request<JsonMap>('/v1/couple')).data;
  } on DioException catch (error) {
    if (error.response?.statusCode == 404) return null;
    rethrow;
  }
});

class CouplePage extends ConsumerStatefulWidget {
  const CouplePage({super.key});

  @override
  ConsumerState<CouplePage> createState() => _CouplePageState();
}

class _CouplePageState extends ConsumerState<CouplePage> {
  final _code = TextEditingController();
  JsonMap? _invite;
  String? _error;
  bool _busy = false;

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _act(Future<void> Function(DateApi api) action) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action(ref.read(apiProvider));
    } catch (error) {
      if (mounted) setState(() => _error = safeError(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _date(JsonMap couple) async {
    final now = DateTime.now().toUtc();
    final today = DateTime(now.year, now.month, now.day);
    final saved = couple['started_on'] as String?;
    final choice = await showDatePicker(
      context: context,
      firstDate: DateTime(1900),
      initialDate: saved == null ? today : DateTime.tryParse(saved) ?? today,
      lastDate: today,
    );
    if (choice == null || !mounted) return;
    await _act((api) async {
      final date = choice.toIso8601String().split('T').first;
      await api.request<JsonMap>(
        '/v1/couple',
        method: 'PATCH',
        data: {'started_on': date},
      );
      if (mounted) ref.invalidate(coupleProvider);
    });
  }

  Future<void> _unlink() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Unlink your accounts?'),
        content: const Text(
          'Both accounts will lose access to this shared space. You will keep your own account.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Unlink'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    await _act((api) async {
      await api.request<void>('/v1/couple', method: 'DELETE');
      if (mounted) {
        setState(() => _invite = null);
        ref.invalidate(coupleProvider);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final result = ref.watch(coupleProvider);
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: const Text('Your shared space')),
      body: SafeArea(
        child: result.when(
          loading: () => const Center(
            child: CircularProgressIndicator(
              semanticsLabel: 'Opening your shared space',
            ),
          ),
          error: (error, _) => Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Padding(
                  padding: const EdgeInsets.all(AlbumStyle.gap),
                  child: Text(safeError(error), textAlign: TextAlign.center),
                ),
                OutlinedButton(
                  onPressed: () => ref.invalidate(coupleProvider),
                  child: const Text('Retry'),
                ),
              ],
            ),
          ),
          data: (couple) => RefreshIndicator(
            onRefresh: () => ref.refresh(coupleProvider.future),
            child: ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              padding: const EdgeInsets.all(AlbumStyle.frame),
              children: [
                if (_error case final error?)
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      error,
                      style: TextStyle(color: theme.colorScheme.error),
                    ),
                  ),
                if (couple == null)
                  ..._pairForm(context)
                else
                  ..._album(context, couple),
              ],
            ),
          ),
        ),
      ),
    );
  }

  List<Widget> _pairForm(BuildContext context) => [
    Text(
      'The album starts with two.',
      style: Theme.of(context).textTheme.headlineMedium,
    ),
    const SizedBox(height: AlbumStyle.gap),
    const Text(
      'Invite your partner, or enter an invitation they gave you. Both people need their own account.',
    ),
    const SizedBox(height: AlbumStyle.frame),
    FilledButton(
      onPressed: _busy
          ? null
          : () => _act((api) async {
              final invite = (await api.request<JsonMap>(
                '/v1/couple/invitations',
                method: 'POST',
              )).data;
              if (mounted) setState(() => _invite = invite);
            }),
      child: const Text('Generate invitation'),
    ),
    if (_invite case final invite?) ...[
      const SizedBox(height: AlbumStyle.gap),
      SelectableText(invite['code'] as String),
      const Text('One use. Expires after 15 minutes.'),
      TextButton.icon(
        onPressed: () async {
          await Clipboard.setData(
            ClipboardData(text: invite['code'] as String),
          );
          if (context.mounted) {
            ScaffoldMessenger.of(
              context,
            ).showSnackBar(const SnackBar(content: Text('Invitation copied.')));
          }
        },
        icon: const Icon(Icons.copy),
        label: const Text('Copy invite'),
      ),
    ],
    const SizedBox(height: AlbumStyle.frame),
    TextField(
      controller: _code,
      decoration: const InputDecoration(labelText: 'Invitation code'),
      autocorrect: false,
      enableSuggestions: false,
    ),
    const SizedBox(height: AlbumStyle.gap),
    OutlinedButton(
      onPressed: _busy
          ? null
          : () => _act((api) async {
              if (_code.text.trim().isEmpty) {
                setState(() => _error = 'Enter the code your partner shared.');
                return;
              }
              await api.request<JsonMap>(
                '/v1/couple/accept',
                method: 'POST',
                data: {'code': _code.text.trim()},
              );
              if (mounted) {
                _code.clear();
                ref.invalidate(coupleProvider);
              }
            }),
      child: const Text('Accept invitation'),
    ),
  ];

  List<Widget> _album(BuildContext context, JsonMap couple) {
    final me =
        ref.watch(sessionProvider).value?['display_name'] as String? ?? '';
    final partner = (couple['partner'] as JsonMap)['display_name'] as String;
    final theme = Theme.of(context);
    final latest = ref.watch(latestReceivedProvider);
    final location = ref.watch(locationProvider).value;
    return [
      DecoratedBox(
        decoration: BoxDecoration(
          color: theme.colorScheme.secondaryContainer,
          borderRadius: BorderRadius.circular(AlbumStyle.radius),
        ),
        child: Padding(
          padding: const EdgeInsets.all(AlbumStyle.frame),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: AlbumStyle.gap,
                children: [
                  if (ref.watch(sessionProvider).value?['id']
                      case final String own)
                    ProfilePortrait(id: own, name: me),
                  if ((couple['partner'] as JsonMap)['id']
                      case final String other)
                    ProfilePortrait(id: other, name: partner),
                ],
              ),
              const SizedBox(height: AlbumStyle.gap),
              Text('OUR ALBUM', style: theme.textTheme.labelLarge),
              const SizedBox(height: AlbumStyle.gap),
              Text('$me & $partner', style: theme.textTheme.displaySmall),
              if (couple['days_together'] case final int days)
                Text('$days ${days == 1 ? 'day' : 'days'} together'),
            ],
          ),
        ),
      ),
      const SizedBox(height: AlbumStyle.gap),
      Text('Latest from your partner', style: theme.textTheme.titleLarge),
      const SizedBox(height: AlbumStyle.gap),
      latest.when(
        loading: () => const LinearProgressIndicator(),
        error: (error, _) => TextButton(
          onPressed: () => ref.invalidate(latestReceivedProvider),
          child: const Text('Could not load latest photo. Retry'),
        ),
        data: (photo) => photo == null
            ? const Text('No photos received yet.')
            : ClipRRect(
                borderRadius: BorderRadius.circular(AlbumStyle.radius),
                child: SizedBox(
                  height: 220,
                  child: PrivateImage(
                    path: '/v1/photos/${photo['id']}',
                    label: 'Latest photo from your partner',
                  ),
                ),
              ),
      ),
      const SizedBox(height: AlbumStyle.gap),
      FilledButton(
        onPressed: () => context.push('/capture'),
        child: const Text('Share a photo'),
      ),
      OutlinedButton(
        onPressed: _busy ? null : () => _date(couple),
        child: Text(
          couple['started_on'] == null
              ? 'Set your anniversary'
              : 'Edit your anniversary',
        ),
      ),
      ListTile(
        contentPadding: EdgeInsets.zero,
        title: const Text('Location sharing'),
        subtitle: Text(
          location == null
              ? 'Location status unavailable'
              : location.distanceMeters != null
              ? '${(location.distanceMeters! / 1000).toStringAsFixed(1)} km apart'
              : 'Your sharing is ${location.enabled ? 'on' : 'off'}',
        ),
        trailing: const Icon(Icons.chevron_right),
        onTap: () => context.go('/map'),
      ),
      TextButton(
        onPressed: _busy ? null : _unlink,
        child: const Text('Unlink accounts'),
      ),
    ];
  }
}
