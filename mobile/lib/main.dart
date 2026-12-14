import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import 'app/theme.dart';
import 'core/date_api.dart';
import 'core/session.dart';
import 'features/auth/auth_pages.dart';
import 'features/couple/couple_page.dart';
import 'features/profile/profile_page.dart';
import 'features/photos/capture_page.dart';
import 'features/photos/gallery_page.dart';
import 'features/location/foreground_sync.dart';
import 'features/location/map_page.dart';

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
      GoRoute(path: '/capture', builder: (_, _) => const CapturePage()),
      GoRoute(
        path: '/avatar',
        builder: (_, _) => const CapturePage(avatar: true),
      ),
      GoRoute(path: '/privacy', builder: (_, _) => const PrivacyPage()),
      ShellRoute(
        builder: (context, state, child) =>
            _AlbumShell(path: state.matchedLocation, child: child),
        routes: [
          GoRoute(path: '/home', builder: (_, _) => const CouplePage()),
          GoRoute(path: '/profile', builder: (_, _) => const ProfilePage()),
          GoRoute(path: '/gallery', builder: (_, _) => const GalleryPage()),
          GoRoute(path: '/map', builder: (_, _) => const MapPage()),
        ],
      ),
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
    builder: (_, child) => ForegroundSync(child: child!),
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

class _AlbumShell extends StatelessWidget {
  const _AlbumShell({required this.path, required this.child});
  final String path;
  final Widget child;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: child,
    bottomNavigationBar: NavigationBar(
      selectedIndex: switch (path) {
        '/gallery' => 1,
        '/map' => 2,
        '/profile' => 3,
        _ => 0,
      },
      onDestinationSelected: (index) =>
          context.go(const ['/home', '/gallery', '/map', '/profile'][index]),
      destinations: const [
        NavigationDestination(icon: Icon(Icons.favorite_border), label: 'Home'),
        NavigationDestination(
          icon: Icon(Icons.photo_library_outlined),
          label: 'Gallery',
        ),
        NavigationDestination(icon: Icon(Icons.map_outlined), label: 'Map'),
        NavigationDestination(
          icon: Icon(Icons.person_outline),
          label: 'Profile',
        ),
      ],
    ),
  );
}
