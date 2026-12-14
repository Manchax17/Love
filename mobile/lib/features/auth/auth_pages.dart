import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/date_api.dart';
import '../../core/session.dart';

class WelcomePage extends StatelessWidget {
  const WelcomePage({super.key});

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Scaffold(
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(AlbumStyle.frame),
          children: [
            const SizedBox(height: 36),
            Text(
              'DATEAPP  /  A PRIVATE ALBUM',
              style: Theme.of(context).textTheme.labelLarge,
            ),
            const SizedBox(height: AlbumStyle.gap),
            DecoratedBox(
              decoration: BoxDecoration(
                color: colors.secondaryContainer,
                borderRadius: BorderRadius.circular(AlbumStyle.radius),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 24,
                  vertical: 52,
                ),
                child: Icon(
                  Icons.favorite_border,
                  size: 88,
                  color: colors.onSecondaryContainer,
                ),
              ),
            ),
            const SizedBox(height: AlbumStyle.frame),
            Text(
              'Make room for two.',
              style: Theme.of(context).textTheme.displaySmall,
            ),
            const SizedBox(height: 8),
            const Text('A private place for the little moments you share.'),
            const SizedBox(height: AlbumStyle.frame),
            FilledButton(
              onPressed: () => context.push('/login'),
              child: const Text('Sign in'),
            ),
            TextButton(
              onPressed: () => context.push('/register'),
              child: const Text('Create account'),
            ),
          ],
        ),
      ),
    );
  }
}

class AuthPage extends ConsumerStatefulWidget {
  const AuthPage({super.key, required this.registration});
  final bool registration;

  @override
  ConsumerState<AuthPage> createState() => _AuthPageState();
}

class _AuthPageState extends ConsumerState<AuthPage> {
  final _email = TextEditingController();
  final _secret = TextEditingController();
  final _name = TextEditingController();
  final _form = GlobalKey<FormState>();
  bool _busy = false;
  String? _problem;

  @override
  void dispose() {
    _email.dispose();
    _secret.dispose();
    _name.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_busy || !_form.currentState!.validate()) return;
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      final session = ref.read(sessionProvider.notifier);
      if (widget.registration) {
        await session.register(_email.text, _secret.text, _name.text);
      } else {
        await session.signIn(_email.text, _secret.text);
      }
    } catch (error) {
      if (mounted) setState(() => _problem = safeError(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final title = widget.registration ? 'Create account' : 'Sign in';
    return Scaffold(
      appBar: AppBar(title: Text(title)),
      body: SafeArea(
        child: Form(
          key: _form,
          child: AutofillGroup(
            child: ListView(
              padding: const EdgeInsets.all(AlbumStyle.frame),
              children: [
                Text(
                  widget.registration
                      ? 'Your own key to the album.'
                      : 'Welcome back.',
                  style: Theme.of(context).textTheme.headlineMedium,
                ),
                const SizedBox(height: AlbumStyle.frame),
                if (widget.registration) ...[
                  TextFormField(
                    controller: _name,
                    maxLength: 80,
                    autofillHints: const [AutofillHints.name],
                    textInputAction: TextInputAction.next,
                    decoration: const InputDecoration(
                      labelText: 'Display name',
                    ),
                    validator: (name) => name == null || name.trim().isEmpty
                        ? 'Enter a name.'
                        : null,
                  ),
                  const SizedBox(height: AlbumStyle.gap),
                ],
                TextFormField(
                  controller: _email,
                  keyboardType: TextInputType.emailAddress,
                  textInputAction: TextInputAction.next,
                  autofillHints: const [AutofillHints.email],
                  autocorrect: false,
                  decoration: const InputDecoration(labelText: 'Email'),
                  validator: (value) =>
                      value == null || !value.trim().contains('@')
                      ? 'Enter your email.'
                      : null,
                ),
                const SizedBox(height: AlbumStyle.gap),
                TextFormField(
                  controller: _secret,
                  obscureText: true,
                  enableSuggestions: false,
                  autocorrect: false,
                  autofillHints: [
                    widget.registration
                        ? AutofillHints.newPassword
                        : AutofillHints.password,
                  ],
                  decoration: InputDecoration(
                    labelText: 'Password',
                    helperText: widget.registration
                        ? 'At least 12 characters'
                        : null,
                  ),
                  validator: (value) =>
                      value == null ||
                          value.isEmpty ||
                          (widget.registration && value.runes.length < 12)
                      ? 'Enter a valid password.'
                      : null,
                  onFieldSubmitted: (_) => _submit(),
                ),
                if (_problem case final error?) ...[
                  const SizedBox(height: AlbumStyle.gap),
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      error,
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  ),
                ],
                const SizedBox(height: AlbumStyle.frame),
                FilledButton(
                  onPressed: _busy ? null : _submit,
                  child: Text(_busy ? 'Connecting…' : title),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
