import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/session.dart';
import 'auth_validation.dart';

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
  final _confirmation = TextEditingController();
  final _name = TextEditingController();
  final _form = GlobalKey<FormState>();
  final _confirmationField = GlobalKey<FormFieldState<String>>();
  bool _busy = false;
  bool _showPassword = false;
  bool _showConfirmation = false;
  String? _problem;

  @override
  void dispose() {
    _email.dispose();
    _secret.dispose();
    _confirmation.dispose();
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
      if (widget.registration) {
        await ref
            .read(apiProvider)
            .register(
              email: _email.text,
              password: _secret.text,
              confirmation: _confirmation.text,
              displayName: _name.text,
            );
        if (mounted) {
          final feedback = ScaffoldMessenger.of(context);
          context.go('/login');
          feedback.showSnackBar(
            const SnackBar(
              content: Text('Request received. You can try signing in now.'),
            ),
          );
        }
      } else {
        await ref
            .read(sessionProvider.notifier)
            .signIn(_email.text, _secret.text);
      }
    } catch (error) {
      if (mounted) setState(() => _problem = authenticationError(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Widget _visibility({
    required bool enabled,
    required String field,
    required VoidCallback toggle,
  }) => IconButton(
    tooltip: '${enabled ? 'Hide' : 'Show'} $field',
    onPressed: toggle,
    icon: Icon(
      enabled ? Icons.visibility_off_outlined : Icons.visibility_outlined,
    ),
  );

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
                    autofillHints: const [AutofillHints.name],
                    textInputAction: TextInputAction.next,
                    decoration: const InputDecoration(
                      labelText: 'Display name',
                      helperText: ' ',
                    ),
                    validator: nameError,
                  ),
                  const SizedBox(height: AlbumStyle.gap),
                ],
                TextFormField(
                  controller: _email,
                  keyboardType: TextInputType.emailAddress,
                  textInputAction: TextInputAction.next,
                  autofillHints: const [AutofillHints.email],
                  autocorrect: false,
                  decoration: const InputDecoration(
                    labelText: 'Email',
                    helperText: ' ',
                  ),
                  validator: emailError,
                ),
                const SizedBox(height: AlbumStyle.gap),
                TextFormField(
                  controller: _secret,
                  obscureText: !_showPassword,
                  enableSuggestions: false,
                  autocorrect: false,
                  autofillHints: [
                    widget.registration
                        ? AutofillHints.newPassword
                        : AutofillHints.password,
                  ],
                  textInputAction: widget.registration
                      ? TextInputAction.next
                      : TextInputAction.done,
                  decoration: InputDecoration(
                    labelText: 'Password',
                    helperText: ' ',
                    suffixIcon: _visibility(
                      enabled: _showPassword,
                      field: 'password',
                      toggle: () =>
                          setState(() => _showPassword = !_showPassword),
                    ),
                  ),
                  validator: widget.registration
                      ? registrationPasswordError
                      : loginPasswordError,
                  onChanged: (_) {
                    if (_confirmation.text.isNotEmpty) {
                      _confirmationField.currentState?.validate();
                    }
                  },
                  onFieldSubmitted: widget.registration
                      ? null
                      : (_) => _submit(),
                ),
                if (widget.registration) ...[
                  _PasswordRequirements(secret: _secret),
                  const SizedBox(height: AlbumStyle.gap),
                  TextFormField(
                    key: _confirmationField,
                    controller: _confirmation,
                    obscureText: !_showConfirmation,
                    enableSuggestions: false,
                    autocorrect: false,
                    autofillHints: const [AutofillHints.newPassword],
                    textInputAction: TextInputAction.done,
                    autovalidateMode: AutovalidateMode.onUserInteraction,
                    decoration: InputDecoration(
                      labelText: 'Confirm password',
                      helperText: ' ',
                      suffixIcon: _visibility(
                        enabled: _showConfirmation,
                        field: 'password confirmation',
                        toggle: () => setState(
                          () => _showConfirmation = !_showConfirmation,
                        ),
                      ),
                    ),
                    validator: (value) => value == null || value.isEmpty
                        ? 'Confirm your password.'
                        : (value == _secret.text ? null : confirmationMismatch),
                    onFieldSubmitted: (_) => _submit(),
                  ),
                ],
                const SizedBox(height: AlbumStyle.gap),
                FilledButton(
                  onPressed: _busy ? null : _submit,
                  child: Text(_busy ? 'Connecting…' : title),
                ),
                if (_problem case final error?)
                  Padding(
                    padding: const EdgeInsets.only(top: AlbumStyle.gap),
                    child: Semantics(
                      liveRegion: true,
                      child: Text(
                        error,
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _PasswordRequirements extends StatelessWidget {
  const _PasswordRequirements({required this.secret});
  final TextEditingController secret;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: secret,
    builder: (context, value, _) {
      final colors = Theme.of(context).colorScheme;
      final length = value.text.runes.length;
      Widget requirement(String label, bool met) => Semantics(
        label: '$label: ${met ? 'met' : 'pending'}',
        container: true,
        excludeSemantics: true,
        child: Row(
          children: [
            Icon(
              met ? Icons.check_circle_outline : Icons.radio_button_unchecked,
              color: met ? colors.primary : colors.onSurfaceVariant,
              size: 18,
            ),
            const SizedBox(width: 8),
            Flexible(child: Text(label)),
          ],
        ),
      );
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          requirement(
            'At least $minimumPasswordCharacters characters',
            length >= minimumPasswordCharacters,
          ),
          requirement(
            'At most $maximumPasswordCharacters characters',
            length > 0 && length <= maximumPasswordCharacters,
          ),
          const Text('Spaces and passphrases are welcome.'),
        ],
      );
    },
  );
}
