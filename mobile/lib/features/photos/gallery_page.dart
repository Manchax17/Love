import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/date_api.dart';
import '../../core/session.dart';
import '../couple/couple_page.dart';
import 'photos.dart';

class GalleryPage extends ConsumerWidget {
  const GalleryPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final couple = ref.watch(coupleProvider);
    final scope = ref.watch(activeSessionScopeProvider);
    return Scaffold(
      appBar: AppBar(title: const Text('Our gallery')),
      body: SafeArea(
        child: couple.when(
          skipLoadingOnRefresh: false,
          loading: () => const Center(child: CircularProgressIndicator()),
          error: (error, _) => Center(child: Text(safeError(error))),
          data: (value) => value == null || scope == null
              ? const Center(child: Text('Link your accounts to share photos.'))
              : _Album(key: ValueKey((scope, value['id']))),
        ),
      ),
    );
  }
}

class _Album extends ConsumerStatefulWidget {
  const _Album({super.key});
  @override
  ConsumerState<_Album> createState() => _AlbumState();
}

class _AlbumState extends ConsumerState<_Album> {
  final _older = <JsonMap>[];
  String? _cursor;
  bool _paged = false;
  bool _busy = false;
  int _generation = 0;
  final _deleting = <String>{};
  List<String>? _firstPageIds;

  static List<String> _idsOf(JsonMap page) =>
      ((page['items'] as List?) ?? const [])
          .cast<JsonMap>()
          .map((item) => '${item['id']}')
          .toList();

  /// A changed first page supersedes every accumulated older page: it may
  /// reflect a remote deletion or upload that the local pages cannot see.
  void _resetPaging(List<String> ids) {
    _firstPageIds = ids;
    _generation++;
    setState(() {
      _older.clear();
      _paged = false;
      _cursor = null;
    });
  }

  Future<void> _loadMore(String cursor) async {
    final generation = _generation;
    setState(() => _busy = true);
    try {
      final uri = Uri(path: '/v1/photos', queryParameters: {'before': cursor});
      final result =
          (await ref.read(apiProvider).request<JsonMap>(uri.toString())).data!;
      if (mounted && generation == _generation) {
        setState(() {
          _older.addAll((result['items'] as List).cast<JsonMap>());
          _paged = true;
          _cursor = result['next_before'] as String?;
        });
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(safeError(error))));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _delete(String id) async {
    if (_deleting.contains(id)) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Delete your photo?'),
        content: const Text('It will be removed from the shared gallery.'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Delete'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() => _deleting.add(id));
    try {
      await ref
          .read(apiProvider)
          .request<void>('/v1/photos/$id', method: 'DELETE');
      if (mounted) {
        _generation++;
        setState(() => _older.removeWhere((item) => item['id'] == id));
        ref.invalidate(photoPageProvider(null));
        ref.invalidate(latestReceivedProvider);
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(safeError(error))));
      }
    } finally {
      if (mounted) setState(() => _deleting.remove(id));
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(photoPageProvider(null), (_, next) {
      final page = next.value;
      if (page == null) return;
      final ids = _idsOf(page);
      final seen = _firstPageIds;
      if (seen == null) {
        _firstPageIds = ids;
      } else if (seen.length != ids.length ||
          !List.generate(
            ids.length,
            (i) => seen[i] == ids[i],
          ).every((e) => e)) {
        _resetPaging(ids);
      }
    });
    final page = ref.watch(photoPageProvider(null));
    return page.when(
      skipLoadingOnRefresh: false,
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (error, _) => Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(safeError(error)),
            OutlinedButton(
              onPressed: () => ref.invalidate(photoPageProvider(null)),
              child: const Text('Retry'),
            ),
          ],
        ),
      ),
      data: (value) {
        final byId = {
          for (final item in [
            ...(value['items'] as List).cast<JsonMap>(),
            ..._older,
          ])
            item['id']: item,
        };
        final before = _paged ? _cursor : value['next_before'] as String?;
        final mine = ref.watch(sessionProvider).value?['id'];
        return RefreshIndicator(
          onRefresh: () {
            _generation++;
            setState(() {
              _older.clear();
              _paged = false;
            });
            return ref.refresh(photoPageProvider(null).future);
          },
          child: ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            padding: const EdgeInsets.all(AlbumStyle.frame),
            children: [
              FilledButton.icon(
                onPressed: () => context.push('/capture'),
                icon: const Icon(Icons.add_a_photo_outlined),
                label: const Text('Share a photo'),
              ),
              if (byId.isEmpty)
                const Padding(
                  padding: EdgeInsets.all(AlbumStyle.gap),
                  child: Text(
                    'No photos yet. Start with a little moment from today.',
                  ),
                ),
              for (final photo in byId.values) ...[
                const SizedBox(height: AlbumStyle.gap),
                ClipRRect(
                  borderRadius: BorderRadius.circular(AlbumStyle.radius),
                  child: SizedBox(
                    height: 230,
                    child: PrivateImage(
                      path: '/v1/photos/${photo['id']}',
                      label: 'Shared photo',
                    ),
                  ),
                ),
                Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    Text((photo['created_at'] as String).split('T').first),
                    if (photo['owner_id'] == mine)
                      TextButton(
                        onPressed: _deleting.contains(photo['id'])
                            ? null
                            : () => _delete(photo['id'] as String),
                        child: const Text('Delete own photo'),
                      ),
                  ],
                ),
              ],
              if (before != null)
                OutlinedButton(
                  onPressed: _busy ? null : () => _loadMore(before),
                  child: const Text('More photos'),
                ),
            ],
          ),
        );
      },
    );
  }
}
