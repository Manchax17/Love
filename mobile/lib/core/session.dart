import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'date_api.dart';

final apiProvider = Provider<DateApi>(
  (ref) => DateApi(const FlutterSecureStorage()),
);

final sessionProvider = AsyncNotifierProvider<SessionController, JsonMap?>(
  SessionController.new,
  // The Boot screen owns retries; Riverpod must not silently re-run restore.
  retry: (_, _) => null,
);

final activeSessionScopeProvider = Provider<Object?>((ref) {
  final profile = ref.watch(sessionProvider).value;
  return profile == null ? null : ref.watch(apiProvider).sessionScope;
});

class SessionController extends AsyncNotifier<JsonMap?> {
  DateApi get _api => ref.read(apiProvider);
  int _transition = 0;

  @override
  Future<JsonMap?> build() {
    final api = ref.watch(apiProvider);
    final loss = api.sessionLoss;
    void clearProfile() {
      if (state.value != null) state = const AsyncData(null);
    }

    loss.addListener(clearProfile);
    ref.onDispose(() => loss.removeListener(clearProfile));
    return api.restore();
  }

  Future<void> signIn(String email, String password) async {
    final transition = ++_transition;
    final previous = _api.sessionScope;
    try {
      final profile = await _api.signIn(email, password);
      if (transition != _transition) throw StateError('Session changed.');
      state = AsyncData(profile);
    } catch (_) {
      if (transition == _transition &&
          !identical(previous, _api.sessionScope)) {
        state = const AsyncData(null);
      }
      rethrow;
    }
  }

  Future<void> rename(String name) async {
    final transition = _transition;
    final scope = _api.sessionScope;
    final response = await _api.request<JsonMap>(
      '/v1/me',
      method: 'PATCH',
      data: {'display_name': name},
    );
    if (transition != _transition || !identical(scope, _api.sessionScope)) {
      throw StateError('Session changed.');
    }
    state = AsyncData(response.data!);
  }

  Future<void> signOut({void Function(SignOutResult)? onResult}) async {
    final transition = ++_transition;
    final pending = _api.signOut();
    state = const AsyncData(null);

    final result = await pending;
    if (ref.mounted && transition == _transition) onResult?.call(result);
  }
}
