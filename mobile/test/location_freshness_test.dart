import 'package:dateapp/features/location/location_state.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('LocationFixGate', () {
    final now = DateTime.utc(2026, 12, 15, 12);

    test('accepts a fresh fix', () {
      final gate = LocationFixGate();
      expect(
        gate.shouldSend(now.subtract(const Duration(seconds: 5)), now),
        isTrue,
      );
    });

    test('rejects stale cached fixes so they cannot appear recent', () {
      final gate = LocationFixGate();
      final stale = now.subtract(const Duration(seconds: 61));
      expect(gate.shouldSend(stale, now), isFalse);
      expect(gate.shouldSend(stale, now), isFalse);
    });

    test('rejects out-of-order and duplicate fixes', () {
      final gate = LocationFixGate();
      final first = now.subtract(const Duration(seconds: 5));
      expect(gate.shouldSend(first, now), isTrue);
      expect(
        gate.shouldSend(
          first.subtract(const Duration(seconds: 1)),
          now.add(const Duration(seconds: 11)),
        ),
        isFalse,
      );
      expect(
        gate.shouldSend(first, now.add(const Duration(seconds: 11))),
        isFalse,
      );
      expect(
        gate.shouldSend(
          first.add(const Duration(seconds: 1)),
          now.add(const Duration(seconds: 11)),
        ),
        isTrue,
      );
    });

    test(
      'throttles bursts and allows retry after an interrupted connection',
      () {
        final gate = LocationFixGate();
        final first = now.subtract(const Duration(seconds: 2));
        expect(gate.shouldSend(first, now), isTrue);
        expect(
          gate.shouldSend(
            first.add(const Duration(seconds: 1)),
            now.add(const Duration(seconds: 5)),
          ),
          isFalse,
        );
        expect(
          gate.shouldSend(
            first.add(const Duration(seconds: 2)),
            now.add(const Duration(seconds: 10)),
          ),
          isTrue,
        );
      },
    );

    test('rejects timestamps too far ahead of the device clock', () {
      final gate = LocationFixGate();
      expect(
        gate.shouldSend(now.add(const Duration(seconds: 6)), now),
        isFalse,
      );
    });

    test('reset clears duplicate and throttle state for a new session', () {
      final gate = LocationFixGate();
      final fix = now.subtract(const Duration(seconds: 2));
      expect(gate.shouldSend(fix, now), isTrue);
      gate.reset();
      expect(gate.shouldSend(fix, now), isTrue);
    });
  });
}
