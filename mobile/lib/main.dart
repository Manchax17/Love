import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import 'app/theme.dart';
import 'core/date_api.dart';
import 'core/session.dart';
import 'features/auth/auth_pages.dart';

void main() => runApp(const MyApp());

class MyApp extends StatelessWidget {
  const MyApp({super.key});

  @override
  Widget build(BuildContext context) => const ProviderScope(child: _DateApp());
}

final _routerProvider = Provider<GoRouter>((ref) {
  final router = GoRouter(
    redirect: (context, state) {
      final session = ref.read(sessionProvider);
      final location = state.matchedLocation;
      if (session.isLoading || session.hasError) {
        return location == '/boot' ? null : '/boot';
      }
      final public = const {
        '/',
        '/login',
        '/register',
        '/boot',
      }.contains(location);
      if (session.value == null) {
        return !public || location == '/boot' ? '/' : null;
      }
      return public ? '/home' : null;
    },
    routes: [
      GoRoute(path: '/', builder: (_, _) => const WelcomePage()),
      GoRoute(path: '/boot', builder: (_, _) => const _BootPage()),
      GoRoute(
        path: '/login',
        builder: (_, _) => const AuthPage(registration: false),
      ),
      GoRoute(
        path: '/register',
        builder: (_, _) => const AuthPage(registration: true),
      ),
      GoRoute(path: '/home', builder: (_, _) => const _AccountHome()),
    ],
  );
  ref.listen(sessionProvider, (_, _) => router.refresh());
  ref.onDispose(router.dispose);
  return router;
});

class _DateApp extends ConsumerWidget {
  const _DateApp();

  @override
  Widget build(BuildContext context, WidgetRef ref) => MaterialApp.router(
    debugShowCheckedModeBanner: false,
    title: 'DateAPP',
    theme: AlbumStyle.theme(Brightness.light),
    darkTheme: AlbumStyle.theme(Brightness.dark),
    routerConfig: ref.watch(_routerProvider),
  );
}

class _BootPage extends ConsumerWidget {
  const _BootPage();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(sessionProvider);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: Padding(
            padding: const EdgeInsets.all(AlbumStyle.frame),
            child: session.hasError
                ? Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        safeError(session.error!),
                        textAlign: TextAlign.center,
                      ),
                      const SizedBox(height: AlbumStyle.gap),
                      FilledButton(
                        onPressed: () => ref.invalidate(sessionProvider),
                        child: const Text('Retry'),
                      ),
                    ],
                  )
                : const CircularProgressIndicator(
                    semanticsLabel: 'Restoring your session',
                  ),
          ),
        ),
      ),
    );
  }
}

class _AccountHome extends ConsumerWidget {
  const _AccountHome();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final profile = ref.watch(sessionProvider).value;
    return Scaffold(
      appBar: AppBar(title: const Text('Your private space')),
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(AlbumStyle.frame),
          children: [
            Text(
              'Hello, ${profile?['display_name'] ?? ''}',
              style: Theme.of(context).textTheme.headlineMedium,
            ),
            const SizedBox(height: AlbumStyle.gap),
            const Text('You are signed in to your own account.'),
            const SizedBox(height: AlbumStyle.frame),
            OutlinedButton(
              onPressed: () async {
                try {
                  await ref.read(sessionProvider.notifier).signOut();
                } catch (error) {
                  if (context.mounted) {
                    ScaffoldMessenger.of(
                      context,
                    ).showSnackBar(SnackBar(content: Text(safeError(error))));
                  }
                }
              },
              child: const Text('Sign out'),
            ),
          ],
        ),
      ),
    );
  }
}
