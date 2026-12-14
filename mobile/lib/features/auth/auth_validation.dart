import 'package:dio/dio.dart';

import '../../core/date_api.dart';

const minimumPasswordCharacters = 15;
const maximumPasswordCharacters = 128;
const passwordTooShort = 'Use at least 15 characters.';
const passwordTooLong = 'Use at most 128 characters.';
const confirmationMismatch = 'Passwords do not match.';
const invalidName = 'Enter a name of 1 to 80 characters.';
const invalidEmail = 'Enter a valid email address.';

final _nameControls = RegExp(r'[\u0000-\u001f\u007f-\u009f]');
final _emailLocal = RegExp(r"[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]{1,64}");
final _domainLabel = RegExp(r'[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?');

String? nameError(String? value) {
  final name = value?.trim() ?? '';
  return name.isEmpty || name.runes.length > 80 || _nameControls.hasMatch(name)
      ? invalidName
      : null;
}

String? emailError(String? value) {
  final email = value?.trim() ?? '';
  final parts = email.split('@');
  if (email.length > 254 ||
      parts.length != 2 ||
      !_whole(_emailLocal, parts.first)) {
    return invalidEmail;
  }
  final labels = parts.last.split('.');
  return labels.length < 2 ||
          labels.any((label) => !_whole(_domainLabel, label))
      ? invalidEmail
      : null;
}

bool _whole(RegExp pattern, String value) =>
    pattern.matchAsPrefix(value)?.end == value.length;

String? registrationPasswordError(String? value) {
  final length = value?.runes.length ?? 0;
  if (length < minimumPasswordCharacters) return passwordTooShort;
  return length > maximumPasswordCharacters ? passwordTooLong : null;
}

String? loginPasswordError(String? value) {
  if (value == null || value.isEmpty) return 'Enter your password.';
  return value.runes.length > maximumPasswordCharacters
      ? passwordTooLong
      : null;
}

String authenticationError(Object error) {
  if (error is DioException) {
    final status = error.response?.statusCode;
    final body = error.response?.data;
    if (status == 422 && body is Map) {
      final message = switch (body['error']) {
        'invalid_display_name' => invalidName,
        'invalid_email' => invalidEmail,
        'password_too_short' => passwordTooShort,
        'password_too_long' => passwordTooLong,
        'password_confirmation_mismatch' => confirmationMismatch,
        'password_blocklisted' =>
          'That password is too common. Choose a different passphrase.',
        _ => null,
      };
      if (message != null) return message;
    }
    if (status == 401) return 'Email or password is incorrect.';
    if (status != null && status >= 500) {
      return 'DateAPP could not complete the request. Try again later.';
    }
  }
  return safeError(error);
}
