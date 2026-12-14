import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'date_api.dart';

final apiProvider = Provider<DateApi>(
  (ref) => DateApi(const FlutterSecureStorage()),
);

final sessionProvider = AsyncNotifierProvider<SessionController, JsonMap?>(
  SessionController.new,
);

class SessionController extends AsyncNotifier<JsonMap?> {
  DateApi get _api => ref.read(apiProvider);

  @override
  Future<JsonMap?> build() => ref.watch(apiProvider).restore();

  Future<void> signIn(String email, String password) async {
    state = AsyncData(await _api.signIn(email, password));
  }

  Future<void> register(String email, String password, String name) async {
    await _api.register(email, password, name);
    await signIn(email, password);
  }

  Future<void> rename(String name) async {
    final response = await _api.request<JsonMap>(
      '/v1/me',
      method: 'PATCH',
      data: {'display_name': name},
    );
    state = AsyncData(response.data!);
  }

  Future<void> signOut() async {
    await _api.signOut();
    state = const AsyncData(null);
  }
}
