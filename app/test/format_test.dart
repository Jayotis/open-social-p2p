import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/format.dart';

void main() {
  test('bytes', () {
    expect(formatBytes(0), '0 B');
    expect(formatBytes(1536), '2 KB');
    expect(formatBytes(52300000), '49.9 MB');
    expect(formatBytes(5 << 30), '5.0 GB');
  });

  test('durations', () {
    expect(formatDuration(42000), '0:42');
    expect(formatDuration(725000), '12:05');
    expect(formatDuration(3723000), '1:02:03');
  });

  test('limit', () {
    expect(formatLimit(600), '10 minutes');
    expect(formatLimit(60), '1 minute');
    expect(formatLimit(90), '1:30');
  });

  test('ago', () {
    final now = DateTime.utc(2026, 10, 21, 12);
    expect(
      formatAgo(now.subtract(const Duration(seconds: 20)), now: now),
      'just now',
    );
    expect(
      formatAgo(now.subtract(const Duration(minutes: 5)), now: now),
      '5 min ago',
    );
    expect(
      formatAgo(now.subtract(const Duration(hours: 3)), now: now),
      '3 h ago',
    );
    expect(
      formatAgo(now.subtract(const Duration(days: 2)), now: now),
      '2 d ago',
    );
  });

  test('a day, with its year when that is another', () {
    final now = DateTime(2026, 12, 16, 12);
    expect(formatDay(DateTime(2026, 3, 3, 23, 59), now: now), '3 March');
    expect(formatDay(DateTime(2026, 12, 31), now: now), '31 December');
    expect(formatDay(DateTime(2025, 12, 31), now: now), '31 December 2025');
    expect(formatDay(DateTime(2027, 1, 1), now: now), '1 January 2027');
    // In her own time zone, whatever the node's record is in.
    final utc = DateTime.utc(2026, 6, 15, 12);
    expect(formatDay(utc, now: now), formatDay(utc.toLocal(), now: now));
  });

  test('a moment to come, today, tomorrow or on its day', () {
    final now = DateTime(2026, 12, 31, 12);
    expect(formatWhen(DateTime(2026, 12, 31, 21, 5), now: now), '21:05 today');
    expect(formatWhen(DateTime(2027, 1, 1, 9), now: now), '09:00 tomorrow');
    expect(
      formatWhen(DateTime(2027, 1, 2), now: now),
      '00:00 on 2 January 2027',
    );
    final march = DateTime(2026, 3, 1, 9);
    expect(
      formatWhen(DateTime(2026, 3, 15, 9), now: march),
      '09:00 on 15 March',
    );
    // Tomorrow is the next day, not 24 hours from now.
    expect(formatWhen(DateTime(2026, 3, 2, 23), now: march), '23:00 tomorrow');
  });

  test('errors from Rust become one line', () {
    final e = AnyhowException(
      "can't reach the home node\n\nCaused by:\n    0: connecting\n    1: timed out\n\nStack backtrace:\n   0: foo",
    );
    expect(
      describeError(e),
      "can't reach the home node: connecting: timed out",
    );
    expect(
      describeError(
        AnyhowException('this device isn\'t paired with this node'),
      ),
      "this device isn't paired with this node",
    );
  });

  test("a file nobody could send is said in plain words, others aren't", () {
    // As the node words it when Kim's computer is off.
    final off = AnyhowException(
      'download of 073f9bb43c failed\n\nCaused by:\n    no provider could send it',
    );
    expect(
      noCopyWords(off, 'Kim'),
      "Kim's node isn't answering, and nobody else with a copy did. "
      'It may be switched off: try again later.',
    );
    expect(noCopyWords(AnyhowException('disk full'), 'Kim'), isNull);
    expect(threadUnreachableWords(off, 'Kim'), isNull);
  });

  test('scrubAddresses removes addresses and long IDs, nothing else', () {
    expect(
      scrubAddresses(
        'Last error: no route to 192.168.1.20:4433 or [2a01:4f8::1]:7842\n'
        'Problem: abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion '
        'is down\n'
        'Endpoint 5f2b9c0e4d7a1b3c8e6f0a2d4b6c8e0f1a3c5e7b9d0f2a4c6e8b0d2f4a6c8e0a\n'
        'Path: relay, 80 ms\nRunning for: 3 h 12 min\nNode version: 0.1.0',
      ),
      'Last error: no route to [ip] or [ip]\n'
      'Problem: [onion] is down\n'
      'Endpoint [id]\n'
      'Path: relay, 80 ms\nRunning for: 3 h 12 min\nNode version: 0.1.0',
    );
  });
}
