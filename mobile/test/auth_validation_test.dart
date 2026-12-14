import 'dart:convert';
import 'dart:io';

import 'package:dateapp/features/auth/auth_validation.dart';
import 'package:dio/dio.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Flutter matches the Rust registration length boundary vectors', () {
    final vectors = jsonDecode(
      File('../fixtures/registration_passwords.json').readAsStringSync(),
    ) as List<dynamic>;
    for (final vector in vectors.cast<Map<String, dynamic>>()) {
      final password = (vector['unit'] as String) * (vector['repeat'] as int);
      final expected = switch (vector['length_error']) {
        'password_too_short' => passwordTooShort,
        'password_too_long' => passwordTooLong,
        null => null,
        _ => fail('Unexpected fixture: ${vector['case']}'),
      };
      expect(
        registrationPasswordError(password),
        expected,
        reason: vector['case'] as String,
      );
    }
    expect(loginPasswordError('legacy-demo12'), isNull);
  });

  test('authentication maps API codes without exposing raw response data', () {
    final request = RequestOptions(path: '/v1/auth/register');
    DioException rejected(int status, String code) => DioException.badResponse(
      statusCode: status,
      requestOptions: request,
      response: Response(
        requestOptions: request,
        statusCode: status,
        data: {
          'error': code,
          'detail': 'internal data that must not be rendered',
        },
      ),
    );
    for (final (code, message) in [
      ('invalid_display_name', invalidName),
      ('invalid_email', invalidEmail),
      ('password_too_short', passwordTooShort),
      ('password_too_long', passwordTooLong),
      ('password_confirmation_mismatch', confirmationMismatch),
      (
        'password_blocklisted',
        'That password is too common. Choose a different passphrase.',
      ),
    ]) {
      expect(authenticationError(rejected(422, code)), message);
    }
    expect(
      authenticationError(rejected(401, 'unauthorized')),
      'Email or password is incorrect.',
    );
    expect(
      authenticationError(rejected(500, 'private_database_detail')),
      'DateAPP could not complete the request. Try again later.',
    );
    expect(
      authenticationError(
        DioException.connectionError(
          requestOptions: request,
          reason: 'private host',
        ),
      ),
      'Could not reach DateAPP. Check your connection and try again.',
    );
  });
}
