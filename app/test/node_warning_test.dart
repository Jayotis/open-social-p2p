import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/node_warning.dart';
import 'package:osp_app/src/rust/api/osp.dart';

import 'plain_words.dart';

/// Android's side: the warning up now, and each one shown.
class FakeNotice implements NodeWarningNotice {
  bool allowed = true;
  bool clearFails = false;
  String? up;
  final shown = <String>[];

  @override
  Future<bool> show(String title, String body) async {
    if (!allowed) return false;
    up = '$title. $body';
    shown.add(up!);
    return true;
  }

  @override
  Future<void> clear() async {
    if (clearFails) throw PlatformException(code: 'no');
    up = null;
  }
}

void main() {
  late Directory dir;
  late FakeNotice notice;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('osp-warning');
    notice = FakeNotice();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  const none = NodeAnswer.noAnswer;
  const answers = NodeAnswer.answered;

  /// One check at [at], a new object each, as each check in the background
  /// is. [internet] is whether the phone has it before, and after.
  Future<bool> check(
    NodeAnswer? found, {
    String at = '14:05',
    (bool, bool) internet = (true, true),
    bool onScreen = false,
  }) {
    final asked = [internet.$1, internet.$2].iterator;
    return NodeWarning(dir.path, notice: notice).check(
      ask: () async => found ?? (throw StateError("the app's own fault")),
      hasInternet: () async => (asked..moveNext()).current,
      onScreen: () => onScreen,
      now: () => DateTime.parse(at.contains(' ') ? at : '2026-12-26 $at'),
    );
  }

  test('the second check in a row without an answer warns her, once', () async {
    expect(await check(none, at: '14:05'), isFalse);
    expect(notice.shown, isEmpty);
    await check(none, at: '14:20');
    expect(notice.shown, [
      "Can't reach your node. It hasn't answered since 14:05, though this "
          "phone has internet. Check that it's switched on and connected.",
    ]);
    expect(protocolWords.hasMatch(notice.up!), isFalse);

    // Hours of it say nothing more, also once she put it away.
    await check(none, at: '14:35');
    notice.up = null;
    await check(none, at: '19:00');
    expect(notice.shown, hasLength(1));
    expect(notice.up, isNull);
  });

  test('a first check on another day is given with its date', () async {
    await check(none, at: '2026-12-25 23:55');
    await check(none, at: '2026-12-26 00:10');
    expect(notice.up, contains('since 2026-12-25 at 23:55, though'));
  });

  test('an answer takes it away, and the count starts anew', () async {
    await check(none);
    expect(await check(answers), isTrue);
    await check(none);
    expect(notice.shown, isEmpty, reason: 'not two in a row');
    await check(none);
    expect(notice.up, isNotNull);

    expect(await check(answers), isTrue);
    expect(notice.up, isNull);
    // The next time it's out of reach is told as the first was.
    await check(none);
    expect(notice.up, isNull);
    await check(none);
    expect(notice.up, isNotNull);
    expect(notice.shown, hasLength(2));
  });

  test('a phone without internet says nothing of the node', () async {
    for (final internet in [(false, false), (false, true), (true, false)]) {
      await check(none, internet: internet);
      await check(none, internet: internet);
      await check(none, internet: internet);
    }
    expect(notice.shown, isEmpty);

    // In between two checks that do count, it takes nothing from them, and
    // it doesn't take a warning away.
    await check(none);
    await check(none, internet: (false, false));
    expect(notice.shown, isEmpty);
    await check(none);
    expect(notice.up, isNotNull);
    await check(none, internet: (false, false));
    expect(notice.up, isNotNull);
  });

  test("a fault of the app's own neither counts nor clears", () async {
    for (var i = 0; i < 3; i++) {
      await expectLater(check(null), throwsStateError);
    }
    expect(notice.shown, isEmpty);
    await check(none);
    await expectLater(check(null), throwsStateError);
    expect(notice.shown, isEmpty);
    await check(none);
    expect(notice.up, isNotNull);
    await expectLater(check(null), throwsStateError);
    expect(notice.up, isNotNull);
  });

  test("a node that doesn't know the phone isn't out of reach", () async {
    for (var i = 0; i < 3; i++) {
      expect(await check(NodeAnswer.notPaired), isFalse);
    }
    expect(notice.shown, isEmpty);
    await check(none);
    await check(none);
    expect(notice.up, isNotNull);
    await check(NodeAnswer.notPaired);
    expect(notice.up, isNull);
  });

  test('a check that ends with the app on screen leaves it to Home', () async {
    await check(none);
    await check(none, onScreen: true);
    expect(notice.shown, isEmpty);
  });

  test('the app reaching the node itself takes it away', () async {
    await check(none);
    await check(none);
    final app = NodeWarning(dir.path, notice: notice);
    // One that didn't go is tried again, 20 seconds later.
    notice.clearFails = true;
    await app.answered();
    expect(notice.up, isNotNull);
    notice.clearFails = false;
    await app.answered();
    expect(notice.up, isNull);
    await app.answered();
    expect(dir.listSync(), isEmpty);
  });

  test('not allowed to notify, she is warned once she allows it', () async {
    notice.allowed = false;
    await check(none, at: '14:05');
    await check(none, at: '14:20');
    await check(none, at: '14:35');
    expect(notice.shown, isEmpty);
    notice.allowed = true;
    await check(none, at: '14:50');
    expect(notice.up, contains('since 14:05'));
  });

  test('a file that can\'t be read counts as none', () async {
    File('${dir.path}/node-unanswered').writeAsStringSync('{"since": "a');
    await check(none);
    expect(notice.shown, isEmpty);
    await check(none);
    expect(notice.up, isNotNull);
  });

  group("the phone's internet", () {
    TestWidgetsFlutterBinding.ensureInitialized();
    const channel = MethodChannel('osp/phone_network');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    tearDown(() => messenger.setMockMethodCallHandler(channel, null));

    test("is what Android says, and none while it can't be told", () async {
      for (final says in [true, false]) {
        messenger.setMockMethodCallHandler(channel, (call) async {
          expect(call.method, 'hasInternet');
          return says;
        });
        expect(await phoneHasInternet(), says);
      }
      messenger.setMockMethodCallHandler(channel, null);
      expect(await phoneHasInternet(), isFalse);
    });
  });
}
