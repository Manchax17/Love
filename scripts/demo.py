#!/usr/bin/env python3
"""Exercise DateAPP on loopback with synthetic users, locations and a fixture JPEG."""

import json
from pathlib import Path
import secrets
from urllib.error import HTTPError
from urllib.request import Request, urlopen


ROOT = Path(__file__).resolve().parents[1]
ORIGIN = 'http://127.0.0.1:3000'
FIXTURE = ROOT / 'backend/tests/fixtures/synthetic-gps.jpg'


def call(method, path, expected, *, token=None, data=None, image=False):
    headers = {}
    if token is not None:
        headers['Authorization'] = f'Bearer {token}'
    if data is not None:
        headers['Content-Type'] = 'image/jpeg' if image else 'application/json'
        if not image:
            data = json.dumps(data).encode()
    request = Request(ORIGIN + path, method=method, headers=headers, data=data)
    try:
        with urlopen(request, timeout=15) as result:
            code, content_type, body = result.status, result.headers.get_content_type(), result.read()
    except HTTPError as result:
        with result:
            code, content_type, body = result.code, result.headers.get_content_type(), result.read()
    if code != expected:
        raise RuntimeError(f'{method} {path}: expected {expected}, got {code}')
    return json.loads(body) if body and content_type == 'application/json' else body


def login(credentials):
    return call('POST', '/v1/auth/login', 200, data=credentials)


def run_demo():
    suffix = secrets.token_hex(6)
    accounts = []
    try:
        assert call('GET', '/health', 200) == {'status': 'ok'}
        for name in ('Demo Alex', 'Demo Blair'):
            credentials = {'email': f'{name.lower().replace(" ", "-")}-{suffix}@example.test', 'password': secrets.token_urlsafe(21)}
            call('POST', '/v1/auth/register', 204, data={**credentials, 'display_name': name, 'password_confirmation': credentials['password']})
            accounts.append(credentials)
        alex, blair = map(login, accounts)
        a = alex['access_token']
        b = blair['access_token']
        invitation = call('POST', '/v1/couple/invitations', 201, token=a)
        call('POST', '/v1/couple/accept', 201, token=b, data={'code': invitation['code']})
        call('PATCH', '/v1/couple', 200, token=a, data={'started_on': '2024-02-29'})
        assert call('GET', '/v1/couple', 200, token=b)['started_on'] == '2024-02-29'
        print('Two real accounts linked and saw the same relationship date.')

        uploaded = call('POST', '/v1/photos', 201, token=a, image=True, data=FIXTURE.read_bytes())
        received = call('GET', '/v1/photos?received=true', 200, token=b)
        assert received['items'][0]['id'] == uploaded['id']
        photo = call('GET', '/v1/photos/' + uploaded['id'], 200, token=b)
        assert photo.startswith(b'\xff\xd8') and b'Exif\0\0' not in photo
        print('Partner downloaded a real S3-backed image without embedded EXIF.')

        for token, longitude in [(a, 0.0), (b, 1.0)]:
            call('PUT', '/v1/location/preference', 204, token=token, data={'enabled': True})
            call('PUT', '/v1/location', 204, token=token, data={'latitude': 0.0, 'longitude': longitude})
        assert 111_100 < call('GET', '/v1/location', 200, token=a)['distance_m'] < 111_300
        call('PUT', '/v1/location/preference', 204, token=a, data={'enabled': False})
        assert call('GET', '/v1/location', 200, token=b)['partner'] is None
        print('Synthetic locations were shared after opt-in and hidden after opt-out.')

        for session in (alex, blair):
            call('POST', '/v1/auth/logout', 204, data={'refresh_token': session['refresh_token']})
            call('GET', '/v1/me', 401, token=session['access_token'])
        print('Both sessions were revoked.')
    finally:
        for credentials in accounts:
            fresh = login(credentials)
            call('DELETE', '/v1/me', 204, token=fresh['access_token'], data={'password': credentials['password']})
        if accounts:
            print(f'Cleaned up {len(accounts)} synthetic accounts; object cleanup runs in the backend.')


if __name__ == '__main__':
    run_demo()
