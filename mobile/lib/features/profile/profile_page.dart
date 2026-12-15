import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/date_api.dart';
import '../../core/session.dart';
import '../photos/photos.dart';

class ProfilePage extends ConsumerStatefulWidget {
  const ProfilePage({super.key});

  @override
  ConsumerState<ProfilePage> createState() => _ProfilePageState();
}

class _ProfilePageState extends ConsumerState<ProfilePage> {
  final _name = TextEditingController();
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _name.text =
        ref.read(sessionProvider).value?['display_name'] as String? ?? '';
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _act(Future<void> Function() action) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await action();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(safeError(error))));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _signOut(SessionController session) async {
    // Use the app messenger, not this page, which is removed on logout.
    final messenger = ScaffoldMessenger.of(context);
    await session.signOut(
      onResult: (result) {
        if (!messenger.mounted) return;
        final local = result.localCleanupConfirmed
            ? 'Signed out on this device.'
            : 'Signed out of the app, but stored credentials could not be confirmed cleared.';
        final remote = result.remoteAcknowledged
            ? 'The server acknowledged the sign-out request.'
            : 'Remote revocation could not be confirmed.';
        messenger.showSnackBar(SnackBar(content: Text('$local $remote')));
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final profile = ref.watch(sessionProvider).value;
    final session = ref.read(sessionProvider.notifier);
    return Scaffold(
      appBar: AppBar(title: const Text('Profile')),
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(AlbumStyle.frame),
          children: [
            if (profile?['id'] case final String id)
              Align(
                alignment: Alignment.centerLeft,
                child: ProfilePortrait(id: id, name: _name.text),
              ),
            TextButton(
              onPressed: () => context.push('/avatar'),
              child: const Text('Change profile photo'),
            ),
            Text(
              profile?['email'] as String? ?? '',
              style: Theme.of(context).textTheme.labelLarge,
            ),
            const SizedBox(height: AlbumStyle.gap),
            TextField(
              controller: _name,
              maxLength: 80,
              decoration: const InputDecoration(labelText: 'Display name'),
            ),
            FilledButton(
              onPressed: _busy
                  ? null
                  : () => _act(() async {
                      await session.rename(_name.text);
                      if (context.mounted) {
                        ScaffoldMessenger.of(context).showSnackBar(
                          const SnackBar(content: Text('Name saved.')),
                        );
                      }
                    }),
              child: const Text('Save name'),
            ),
            const SizedBox(height: AlbumStyle.frame),
            TextButton(
              onPressed: () => context.push('/privacy'),
              child: const Text('Privacy settings'),
            ),
            OutlinedButton(
              onPressed: _busy ? null : () => _act(() => _signOut(session)),
              child: const Text('Sign out'),
            ),
          ],
        ),
      ),
    );
  }
}
