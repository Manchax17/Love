import 'dart:typed_data';

import 'package:dio/dio.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/date_api.dart';
import '../../core/session.dart';

final photoPageProvider = FutureProvider.autoDispose.family<JsonMap, String?>((
  ref,
  before,
) async {
  if (ref.watch(activeSessionScopeProvider) == null) {
    throw StateError('No active session.');
  }
  final uri = Uri(
    path: '/v1/photos',
    queryParameters: before == null ? null : {'before': before},
  );
  return (await ref.watch(apiProvider).request<JsonMap>(uri.toString())).data!;
});

final latestReceivedProvider = FutureProvider.autoDispose<JsonMap?>((
  ref,
) async {
  if (ref.watch(activeSessionScopeProvider) == null) return null;
  final page =
      (await ref
              .watch(apiProvider)
              .request<JsonMap>('/v1/photos?received=true'))
          .data!;
  final items = page['items'] as List<dynamic>;
  return items.isEmpty ? null : items.first as JsonMap;
});

final imageProvider = FutureProvider.autoDispose.family<Uint8List, String>((
  ref,
  path,
) async {
  if (ref.watch(activeSessionScopeProvider) == null) {
    throw StateError('No active session.');
  }
  final reply = await ref
      .watch(apiProvider)
      .request<Uint8List>(path, responseType: ResponseType.bytes);
  return reply.data!;
});

class PrivateImage extends ConsumerWidget {
  const PrivateImage({
    super.key,
    required this.path,
    required this.label,
    this.avatar = false,
  });
  final String path;
  final String label;
  final bool avatar;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final image = ref.watch(imageProvider(path));
    return image.when(
      skipLoadingOnRefresh: false,
      loading: () => const Center(
        child: CircularProgressIndicator(semanticsLabel: 'Loading photo'),
      ),
      error: (error, _) => Center(
        child: avatar
            ? Icon(Icons.person_outline, semanticLabel: label)
            : const Text('Photo unavailable'),
      ),
      data: (bytes) => Image.memory(
        bytes,
        semanticLabel: label,
        fit: BoxFit.cover,
        cacheWidth: avatar ? 144 : 960,
        width: double.infinity,
        height: double.infinity,
      ),
    );
  }
}

class ProfilePortrait extends StatelessWidget {
  const ProfilePortrait({super.key, required this.id, required this.name});
  final String id;
  final String name;
  @override
  Widget build(BuildContext context) => CircleAvatar(
    radius: 30,
    child: ClipOval(
      child: SizedBox.square(
        dimension: 60,
        child: PrivateImage(
          path: '/v1/users/$id/avatar',
          label: '$name’s profile photo',
          avatar: true,
        ),
      ),
    ),
  );
}
