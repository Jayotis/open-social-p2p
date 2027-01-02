import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/community_notes.dart';
import 'package:osp_app/community_words.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/community_thread_screen.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';
import 'package:osp_app/widgets/emoji_sheet.dart';

import 'community_fixture.dart';
import 'plain_words.dart';

const kim = '8a88e3dd7409f195';

/// A reply on [ThreadNode].
class Said {
  Said(
    this.id,
    this.text, {
    this.under,
    this.own = false,
    this.author = 'Bob',
    this.ms,
  });

  final String id;

  /// When it was written, if it wasn't long ago.
  final int? ms;
  final String? under;
  final bool own;
  final String author;
  String? text;
  bool waiting = false;
}

/// Her node with one thread, as far as writing in it goes: it signs what she
/// writes, takes it back, and answers pages of what it holds. Single emoji
/// that nothing answers are reactions.
class ThreadNode extends FakeApp {
  final talk = <Said>[];
  CommunityMayReply can = may(profile: CommunityShowsProfile.notAsked);
  int? closedMs;
  CommunityNotShown? gone;

  /// Why it refuses what she writes, or how asking it fails: before it was
  /// asked, or with its answer lost on the way.
  CommunityNoReply? refuses;
  bool unreachable = false;

  /// The next this many answers get lost on the way.
  int answersLost = 0;

  /// Until when an answer is on its way.
  Completer<void>? answering;

  /// The replies signed, by what asks for each, and every salt that came.
  final signed = <(String?, String, String), String>{};
  final salts = <String>[];
  int _salts = 0;

  @override
  String communityNewSalt() => 'salt${_salts++}';

  final written = <(String?, String)>[];
  final answers = <bool>[];
  int _at = 0;

  /// The emoji these tests use. The real check goes by the table nodes use.
  static const _emoji = {...quickEmoji, '🍅', '🌶️'};

  @override
  bool communityOneEmoji({required String text}) => _emoji.contains(text);

  @override
  bool communityEmojiReply({required String text}) =>
      text.trim().split(RegExp(r'\s+')).every(_emoji.contains);

  int _ms(Said s) => s.ms ?? start + talk.indexOf(s);

  List<Said> _under(String? id) => [
    for (final s in talk)
      if (s.under == id) s,
  ];

  bool _reaction(Said s) => _emoji.contains(s.text) && _under(s.id).isEmpty;

  /// Something of it, or something under it, is left to show.
  bool _stands(Said s) => s.text != null || _under(s.id).any(_stands);

  List<CommunityReaction> _reactions(String? on) {
    final kinds = <String, List<Said>>{};
    for (final s in _under(on).where(_reaction)) {
      kinds.putIfAbsent(s.text!, () => []).add(s);
    }
    return [
      for (final MapEntry(:key, :value) in kinds.entries)
        CommunityReaction(
          emoji: key,
          count: value.length,
          own: value.where((s) => s.own).firstOrNull?.id,
        ),
    ];
  }

  List<Said> _replies(String? id) => [
    for (final s in _under(id))
      if (!_reaction(s) && _stands(s)) s,
  ];

  CommunityReplyItem _item(Said s, int depth, int left) => said(
    s.id,
    under: s.under,
    author: s.own ? 'Kim' : s.author,
    text: s.text,
    gone: s.text == null ? CommunityNotShown.deleted : null,
    own: s.own,
    waiting: s.waiting,
    ms: _ms(s),
    depth: depth,
    answers: _replies(s.id).length,
    left: left,
    reactions: _reactions(s.id),
  );

  @override
  Future<CommunityThreadView> communityThread({
    required String id,
    required String post,
    String? under,
    required bool newest,
    CommunityReplyPlace? after,
    required bool keep,
  }) async {
    if (unreachable) throw Exception('no contact');
    final rows = <CommunityReplyItem>[];
    void add(Said s, int depth) {
      final answers = _replies(s.id);
      final shown = depth >= 3 ? const <Said>[] : answers.take(3).toList();
      rows.add(_item(s, depth, answers.length - shown.length));
      for (final a in newest ? shown.reversed : shown) {
        add(a, depth + 1);
      }
    }

    var some = _replies(under);
    if (newest) some = some.reversed.toList();
    if (after != null) {
      some = some.skipWhile((s) => s.id != after.reply).skip(1).toList();
    }
    for (final s in some.take(20)) {
      add(s, 0);
    }
    final above = <CommunityReplyItem>[];
    for (
      var at = talk.where((s) => s.id == under).firstOrNull;
      at != null;
      at = talk.where((s) => s.id == at!.under).firstOrNull
    ) {
      above.insert(0, _item(at, 0, 0));
    }
    return view(
      rows,
      post: posted(
        'tomatoes',
        replies: talk.where((s) => !_reaction(s) && s.text != null).length,
        closedMs: closedMs,
        gone: gone,
      ),
      reactions: _reactions(null),
      above: above,
      next: some.length <= 20
          ? null
          : CommunityReplyPlace(ms: _ms(some[19]), reply: some[19].id),
      mayReply: can,
    );
  }

  @override
  Future<CommunityReplySent> communityReply({
    required String id,
    required String post,
    String? parent,
    required String text,
    required String salt,
  }) async {
    if (unreachable) throw Exception('no contact');
    salts.add(salt);
    // As the node does: the same words with the same salt are the reply it
    // signed then.
    var it = signed[(parent, text, salt)];
    if (it == null) {
      if (refuses != null) {
        return CommunityReplySent(
          whyNot: refuses,
          againMs: refuses == CommunityNoReply.dayFull ? can.dayEndsMs : null,
        );
      }
      written.add((parent, text));
      it = 'mine${_at++}';
      signed[(parent, text, salt)] = it;
      talk.add(
        Said(
          it,
          text,
          under: parent,
          own: true,
          ms: DateTime.now().millisecondsSinceEpoch,
        )..waiting = true,
      );
    }
    await answering?.future;
    if (answersLost > 0) {
      answersLost--;
      throw Exception('the connection was lost');
    }
    return CommunityReplySent(id: it);
  }

  @override
  Future<void> communityDeleteReply({
    required String id,
    required String reply,
  }) async {
    if (unreachable) throw Exception('no contact');
    talk.firstWhere((s) => s.id == reply && s.own).text = null;
  }

  @override
  Future<void> communityShowProfile({
    required String id,
    required bool shown,
  }) async {
    answers.add(shown);
    final now = shown ? CommunityShowsProfile.yes : CommunityShowsProfile.no;
    can = may(text: can.text, close: can.close, profile: now);
    about = CommunityAboutView(
      name: 'Gardeners',
      founders: const [],
      rules: '',
      noLongerFits: false,
      profile: now,
    );
  }

  @override
  Future<void> communityCloseThread({
    required String id,
    required String post,
    required bool closed,
  }) async => closedMs = closed ? start : null;
}

void main() {
  late Directory root;
  late ThreadNode app;
  late HomeNode node;

  HomeNode open() =>
      HomeNode.forTests(
          app,
          UploadsFolder(
            Directory('${root.path}/uploads'),
            pickerDir: Directory('${root.path}/cache'),
          ),
        )
        ..notes = CommunityNotes(File('${root.path}/community-notes.json'))
        ..paired = const NodeInfo(
          name: 'Kim',
          identity: kim,
          paired: '2026-11-14T00:00:00Z',
        )
        ..reachability = Reachability.online;

  setUp(() {
    root = Directory.systemTemp.createTempSync('community_writing_test');
    app = ThreadNode();
    node = open();
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  Future<void> thread(WidgetTester tester, {String? under}) async {
    phoneSized(tester);
    await tester.pumpWidget(
      MaterialApp(
        home: CommunityThreadScreen(
          key: UniqueKey(),
          node: node,
          community: 'gardeners',
          communityName: 'Gardeners',
          post: 'tomatoes',
          under: under,
          look: ThreadLook(),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  final field = find.byType(TextField);
  final send = find.byTooltip('Send reply');
  String typed(WidgetTester tester) =>
      tester.widget<TextField>(field).controller!.text;
  bool canSend(WidgetTester tester) =>
      tester
          .widget<IconButton>(
            find.ancestor(of: send, matching: find.byType(IconButton)).first,
          )
          .onPressed !=
      null;

  Future<void> write(WidgetTester tester, String text) async {
    await tester.enterText(field, text);
    await tester.pump();
    await tester.tap(send);
    await tester.pumpAndSettle();
  }

  /// Top to bottom on the screen.
  void inOrder(WidgetTester tester, List<String> texts) {
    final ys = [for (final t in texts) tester.getTopLeft(find.text(t)).dy];
    expect([...ys]..sort(), ys, reason: '$texts');
  }

  group('a reply', () {
    setUp(() => app.can = may());

    testWidgets('to the post is in its place at once, and says that it waits '
        'until another node has it', (tester) async {
      app.talk.add(Said('a', 'Mine are still green'));
      await thread(tester);
      expect(find.text('Reply to Alice'), findsOneWidget);
      expect(canSend(tester), false, reason: 'nothing written yet');
      await write(tester, 'Mine too');
      expect(app.written, [(null, 'Mine too')]);
      expect(typed(tester), '');
      inOrder(tester, ['Mine are still green', 'Mine too', waitingWords]);
      expect(find.text('Show new replies'), findsNothing);
      expectPlainWords(tester);

      app.talk.last.waiting = false;
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text(waitingWords), findsNothing);
      expect(find.text('Mine too'), findsOneWidget);
    });

    testWidgets('to a reply says whom it answers, and stands under that', (
      tester,
    ) async {
      app.talk.addAll([
        Said('a', 'Mine are still green'),
        Said('b', 'Two weeks ago already'),
      ]);
      await thread(tester);
      // The first Reply is the post's.
      await tester.tap(find.text('Reply').at(1));
      await tester.pumpAndSettle();
      expect(find.text('Answering Bob: Mine are still green'), findsOneWidget);
      await write(tester, 'Is it the nights?');
      expect(app.written, [('a', 'Is it the nights?')]);
      inOrder(tester, [
        'Mine are still green',
        'Is it the nights?',
        'Two weeks ago already',
      ]);
      expect(
        tester.getTopLeft(find.text('Is it the nights?')).dx,
        greaterThan(tester.getTopLeft(find.text('Mine are still green')).dx),
      );
      expect(find.textContaining('Answering'), findsNothing);

      // She starts on another one, and takes it back.
      await tester.tap(find.text('Reply').last);
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Not to this one'));
      await tester.pumpAndSettle();
      await write(tester, 'To all of you');
      expect(app.written.last, (null, 'To all of you'));
    });

    testWidgets('on a page about one reply goes to that one', (tester) async {
      app.talk.addAll([Said('a', 'One'), Said('b', 'Two', under: 'a')]);
      await thread(tester, under: 'a');
      expect(find.text('Reply to Bob'), findsOneWidget);
      await write(tester, 'Three');
      expect(app.written, [('a', 'Three')]);
      inOrder(tester, ['One', 'Two', 'Three']);
    });

    testWidgets('in a long thread is shown to her, and what comes before it '
        'can still be read', (tester) async {
      for (var i = 0; i < 30; i++) {
        app.talk.add(Said('r$i', 'Reply number $i'));
      }
      await thread(tester);
      await write(tester, 'The last word');
      expect(find.text('The last word'), findsOneWidget);
      expect(find.text('More replies'), findsOneWidget);
      await tester.tap(find.text('More replies'));
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(
        find.text('The last word'),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      inOrder(tester, ['Reply number 29', 'The last word']);
      expect(find.text('More replies'), findsNothing);
    });

    testWidgets('comes first where the newest do', (tester) async {
      app.talk.add(Said('a', 'Mine are still green'));
      await thread(tester);
      await tester.tap(find.byTooltip('Order of replies'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Newest replies first'));
      await tester.pumpAndSettle();
      await write(tester, 'Mine too');
      inOrder(tester, ['Mine too', 'Mine are still green']);
    });

    testWidgets('her node refuses leaves her words in the field, and says '
        'why', (tester) async {
      await thread(tester);
      for (final why in CommunityNoReply.values) {
        app.refuses = why;
        await write(tester, 'Mine too');
        final words = refusedWords(
          why,
          community: 'Gardeners',
          aDay: 100,
          againMs: why == CommunityNoReply.dayFull ? app.can.dayEndsMs : null,
        );
        expect(find.text(words), findsOneWidget, reason: '$why');
        expect(typed(tester), 'Mine too');
        expectPlainWords(tester);
      }
      expect(app.written, isEmpty);
      app.refuses = null;
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(app.written, [(null, 'Mine too')]);
    });

    testWidgets('whose answer was lost on the way is not sent twice', (
      tester,
    ) async {
      app.answersLost = 1;
      await thread(tester);
      await write(tester, 'Mine too');
      expect(app.written, [(null, 'Mine too')]);
      expect(typed(tester), '', reason: 'nothing is left to send again');
      expect(find.text('Mine too'), findsOneWidget);
      expect(find.textContaining("Couldn't send it"), findsNothing);
    });

    testWidgets('whose answer never came is the same one when she sends it '
        'again, also after the app was stopped', (tester) async {
      app.answersLost = 2;
      await thread(tester);
      await write(tester, 'Mine too');
      expect(find.textContaining("Couldn't send it"), findsOneWidget);
      expect(typed(tester), 'Mine too');
      node.dispose();
      node = open();
      await thread(tester);
      expect(typed(tester), 'Mine too');
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(app.written, [(null, 'Mine too')], reason: 'signed once');
      expect(app.salts.toSet(), {'salt0'});
      expect(typed(tester), '');

      // The same words once more, now that it's there, are another reply.
      await write(tester, 'Mine too');
      expect(app.written.length, 2);
      expect(app.salts.last, 'salt1');
    });

    testWidgets('with other words after one that failed is another one', (
      tester,
    ) async {
      app.answersLost = 2;
      await thread(tester);
      await write(tester, 'Mine too');
      await write(tester, 'Mine too, all of them');
      expect(app.written.last, (null, 'Mine too, all of them'));
      expect(app.salts.toSet(), {'salt0', 'salt1'});
    });

    testWidgets('is gone from the field though she left before the answer', (
      tester,
    ) async {
      app.answering = Completer();
      await thread(tester);
      await tester.enterText(field, 'Mine too');
      await tester.pump();
      await tester.tap(send);
      await tester.pump();
      await tester.pumpWidget(const SizedBox());
      app.answering!.complete();
      app.answering = null;
      await tester.pumpAndSettle();
      await thread(tester);
      expect(typed(tester), '');
      expect(find.text('Mine too'), findsOneWidget);
    });

    testWidgets('on its way leaves what she goes on writing, and to whom', (
      tester,
    ) async {
      app.talk.add(Said('a', 'Mine are still green'));
      app.answering = Completer();
      await thread(tester);
      await tester.enterText(field, 'Mine too');
      await tester.pump();
      await tester.tap(send);
      await tester.pump();
      await tester.tap(find.text('Reply').at(1));
      await tester.enterText(field, 'Is it the nights?');
      app.answering!.complete();
      app.answering = null;
      await tester.pumpAndSettle();
      expect(typed(tester), 'Is it the nights?');
      expect(find.text('Answering Bob: Mine are still green'), findsOneWidget);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(app.written, [(null, 'Mine too'), ('a', 'Is it the nights?')]);
      expect(typed(tester), '');
    });

    testWidgets('to one further on than she has read opens there', (
      tester,
    ) async {
      for (var i = 0; i < 25; i++) {
        app.talk.add(Said('r$i', 'Reply number $i'));
      }
      node.notes!.keep(
        'gardeners',
        'tomatoes',
        null,
        const ReplyDraft(text: 'Yes', to: 'r22', name: 'Bob'),
      );
      await thread(tester);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(app.written, [('r22', 'Yes')]);
      // A page about that one, with hers under it.
      expect(find.text('See the whole thread'), findsOneWidget);
      inOrder(tester, ['Reply number 22', 'Yes']);
    });

    testWidgets('keeps its words in the field when the thread closes or the '
        'day is used up meanwhile', (tester) async {
      for (final (now, words) in [
        (() => app.closedMs = start, closedWords(start)),
        (() => app.can = may(left: 0), dayFullWords(100, app.can.dayEndsMs)),
      ]) {
        app
          ..closedMs = null
          ..can = may();
        await thread(tester);
        await tester.enterText(field, 'Half a thou');
        await tester.pump();
        now();
        await tester.pump(const Duration(seconds: 16));
        await tester.pumpAndSettle();
        expect(typed(tester), 'Half a thou');
        expect(find.text(words), findsOneWidget);
        expect(canSend(tester), false);
        expectPlainWords(tester);
        // Once she takes them out there's nothing to keep the field for.
        await tester.enterText(field, '');
        await tester.pumpAndSettle();
        expect(field, findsNothing);
        expect(find.text(words), findsOneWidget);
      }
    });

    testWidgets('can be written with large letters and the keyboard up', (
      tester,
    ) async {
      app.can = may(text: false, left: 9, aDay: 10);
      phoneSized(tester);
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await thread(tester);
      tester.view.viewInsets = const FakeViewPadding(bottom: 1100);
      await tester.pumpAndSettle();
      expect(tester.takeException(), null);
      final keyboard = (2700 - 1100) / 3;
      for (final it in [field, send]) {
        final at = tester.getRect(it);
        expect(at.bottom, lessThanOrEqualTo(keyboard));
        expect(at.top, greaterThan(0));
      }
      await write(tester, '🍅');
      expect(app.written, [(null, '🍅')]);
    });

    testWidgets('she wrote before is not taken for the one that failed', (
      tester,
    ) async {
      app.talk.add(Said('a', 'Mine too', own: true));
      await thread(tester);
      app.unreachable = true;
      await write(tester, 'Mine too');
      expect(typed(tester), 'Mine too');
    });

    testWidgets('that could not be sent stays in the field', (tester) async {
      await thread(tester);
      app.unreachable = true;
      await write(tester, 'Mine too');
      expect(find.textContaining("Couldn't send it"), findsOneWidget);
      expect(typed(tester), 'Mine too');
    });

    testWidgets('too long for a reply is said before it is sent', (
      tester,
    ) async {
      await thread(tester);
      await tester.enterText(field, 'ä' * 2001);
      await tester.pump();
      expect(find.text('Too long: 4002 of 4000 bytes'), findsOneWidget);
      expect(canSend(tester), false);
    });
  });

  group('before text is open to her', () {
    setUp(() => app.can = may(text: false, left: 9, aDay: 10));

    testWidgets('she is told before she types, and only emoji are taken', (
      tester,
    ) async {
      await thread(tester);
      expect(find.text(emojiOnlyWords), findsOneWidget);
      expect(find.text('Reply with emoji to Alice'), findsOneWidget);
      await tester.enterText(field, 'Mine too');
      expect(typed(tester), '');
      await tester.enterText(field, '🍅');
      expect(typed(tester), '🍅');
      await tester.enterText(field, '🍅 yes');
      expect(typed(tester), '🍅');
      await write(tester, '🍅 🍅');
      expect(app.written, [(null, '🍅 🍅')]);
      expectPlainWords(tester);
    });
  });

  group('her profile', () {
    testWidgets('is asked about before her first written reply, and the '
        'reply goes with either answer', (tester) async {
      await thread(tester);
      await write(tester, 'Mine too');
      expect(find.text('Show who you are in Gardeners?'), findsOneWidget);
      for (final line in showProfileWords('Gardeners', kim)) {
        expect(find.text(line), findsOneWidget);
      }
      expectPlainWords(tester);
      expect(app.written, isEmpty, reason: 'nothing goes before she answers');

      // Going back answers nothing and sends nothing.
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expect([...app.answers, ...app.written], isEmpty);
      expect(typed(tester), 'Mine too');

      await tester.tap(send);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Stay as 8a88e3dd74'));
      await tester.pumpAndSettle();
      expect(app.answers, [false]);
      expect(app.written, [(null, 'Mine too')]);

      // It isn't asked again.
      await write(tester, 'And basil');
      expect(app.answers, [false]);
      expect(app.written.last, (null, 'And basil'));
    });

    testWidgets('goes along if she says so', (tester) async {
      await thread(tester);
      await write(tester, 'Mine too');
      await tester.tap(find.text('Show my profile'));
      await tester.pumpAndSettle();
      expect(app.answers, [true]);
      expect(app.written, [(null, 'Mine too')]);
    });

    testWidgets('is not asked about for a reaction, which says once how '
        'others see her', (tester) async {
      app.talk.add(Said('a', 'Mine are still green')..text = 'Green still');
      app.talk.add(Said('b', '👍', author: 'Jo'));
      await thread(tester);
      await tester.tap(find.text('👍 1'));
      await tester.pumpAndSettle();
      expect(app.written, [(null, '👍')]);
      expect(app.answers, isEmpty);
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.text('👍 2'), findsOneWidget);
      expect(find.text(seenAsWords(kim)), findsOneWidget);
      await tester.tap(find.text('Show who you are here'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Show my profile'));
      await tester.pumpAndSettle();
      expect(app.answers, [true]);
      expect(find.text(seenAsWords(kim)), findsNothing);
    });

    testWidgets('how others see her is said once, and not again after the '
        'app was stopped', (tester) async {
      await thread(tester);
      await write(tester, '👍');
      expect(app.written, [(null, '👍')]);
      await tester.tap(find.text('👍 1'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('React'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('🎉'));
      await tester.pumpAndSettle();
      expect(find.text(seenAsWords(kim)), findsOneWidget);
      node.dispose();
      node = open();
      await thread(tester);
      await tester.tap(find.byTooltip('React'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('😂'));
      await tester.pumpAndSettle();
      expect(app.written.length, 3);
      expect(find.text(seenAsWords(kim)), findsNothing);
      expect(app.answers, isEmpty);
    });

    testWidgets('here is shown and changed on the community\'s page', (
      tester,
    ) async {
      phoneSized(tester);
      await tester.pumpWidget(
        MaterialApp(
          home: CommunityScreen(node: node, id: 'gardeners', name: 'gard'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('About'));
      await tester.pumpAndSettle();
      expect(
        find.text(profileHereWords(CommunityShowsProfile.no, kim)),
        findsOneWidget,
      );
      await tester.tap(find.text('Your profile here'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Show my profile'));
      await tester.pumpAndSettle();
      expect(find.text('Shown with what you write'), findsOneWidget);
      await tester.tap(find.text('Your profile here'));
      await tester.pumpAndSettle();
      expect(find.text(stopShowingWords), findsOneWidget);
      expectPlainWords(tester);
      await tester.tap(find.text('Stop showing it'));
      await tester.pumpAndSettle();
      expect(app.answers, [true, false]);
      expect(
        find.text(profileHereWords(CommunityShowsProfile.no, kim)),
        findsOneWidget,
      );
    });
  });

  testWidgets('what she answered in a thread shows on the community\'s page '
      'she comes back to', (tester) async {
    app.posts = (_, _, _) => CommunityPostsPage(posts: [posted('tomatoes')]);
    phoneSized(tester);
    await tester.pumpWidget(
      MaterialApp(
        home: CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Tomatoes are in'));
    await tester.pumpAndSettle();
    await write(tester, 'Mine too');
    await tester.tap(find.text('Show my profile'));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(find.text('Shown with what you write'), findsOneWidget);
  });

  group('a reaction', () {
    setUp(() => app.can = may());

    testWidgets('is added with a tap and taken back with the next', (
      tester,
    ) async {
      app.talk.addAll([
        Said('a', 'Mine are still green'),
        Said('b', '👍', under: 'a', author: 'Jo'),
      ]);
      await thread(tester);
      await tester.tap(find.text('👍 1'));
      await tester.pumpAndSettle();
      expect(app.written, [('a', '👍')]);
      expect(find.text('👍 2'), findsOneWidget);
      await tester.tap(find.text('👍 2'));
      await tester.pumpAndSettle();
      expect(find.text('👍 1'), findsOneWidget);
      expect(app.talk.last.text, null, reason: 'hers was taken back');
      expect(find.text(seenAsWords(kim)), findsNothing);
    });

    testWidgets('of hers can be taken back in a closed thread and with the '
        "day's replies used up", (tester) async {
      for (final closed in [true, false]) {
        app
          ..talk.clear()
          ..closedMs = closed ? start : null
          ..can = may(left: closed ? 97 : 0);
        app.talk.addAll([
          Said('a', '👍', own: true),
          Said('b', '🎉', author: 'Jo'),
        ]);
        await thread(tester);
        // Hers, and not one that would be new.
        await tester.tap(find.text('🎉 1'));
        await tester.pumpAndSettle();
        expect(app.written, isEmpty);
        await tester.tap(find.text('👍 1'));
        await tester.pumpAndSettle();
        expect(find.text('👍 1'), findsNothing);
        expect(app.talk.first.text, null);
      }
    });

    testWidgets("doesn't put away the button for new replies", (tester) async {
      for (var i = 0; i < 25; i++) {
        app.talk.add(Said('r$i', 'Reply number $i'));
      }
      await thread(tester);
      // Jo's comes further on than she has read.
      app.talk.add(Said('jo', 'The last word', author: 'Jo'));
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('Show new replies'), findsOneWidget);
      await tester.tap(find.byTooltip('React').first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('👍'));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('Show new replies'), findsOneWidget);
    });

    testWidgets('can be any emoji from the keyboard, and one only', (
      tester,
    ) async {
      await thread(tester);
      await tester.tap(find.byTooltip('React'));
      await tester.pumpAndSettle();
      final other = find.widgetWithText(
        TextField,
        'Any other, from your keyboard',
      );
      await tester.enterText(other, 'yes');
      await tester.pumpAndSettle();
      expect(find.text('One emoji, and nothing else'), findsOneWidget);
      await tester.enterText(other, '🌶️');
      await tester.pumpAndSettle();
      expect(app.written, [(null, '🌶️')]);
      expect(find.text('🌶️ 1'), findsOneWidget);
    });
  });

  group('her own reply', () {
    setUp(() => app.can = may());

    Future<void> delete(WidgetTester tester, {bool sure = true}) async {
      await tester.tap(find.byTooltip('More about your reply'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();
      expect(find.text('Delete your reply?'), findsOneWidget);
      expect(find.text(deleteReplyWords), findsOneWidget);
      await tester.tap(
        sure
            ? find.widgetWithText(FilledButton, 'Delete')
            : find.text('Cancel'),
      );
      await tester.pumpAndSettle();
    }

    testWidgets('goes when she says so, without a line behind it', (
      tester,
    ) async {
      app.talk.addAll([Said('a', 'One'), Said('b', 'Two', own: true)]);
      await thread(tester);
      await delete(tester, sure: false);
      expect(find.text('Two'), findsOneWidget);
      await delete(tester);
      expect(find.text('Two'), findsNothing);
      expect(find.text('Deleted by its author'), findsNothing);
      expect(find.text('Show new replies'), findsNothing);
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('Show new replies'), findsNothing);
    });

    testWidgets('leaves a line where somebody reacted to it', (tester) async {
      app.talk.addAll([
        Said('a', 'One', own: true),
        Said('b', '👍', under: 'a', author: 'Jo'),
      ]);
      await thread(tester);
      await delete(tester);
      expect(find.text('One'), findsNothing);
      expect(find.text('Deleted by its author'), findsOneWidget);
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('Show new replies'), findsNothing);
    });

    testWidgets('leaves what people answered', (tester) async {
      app.talk.addAll([
        Said('a', 'One', own: true),
        Said('b', 'Two', under: 'a'),
      ]);
      await thread(tester);
      await delete(tester);
      expect(find.text('One'), findsNothing);
      inOrder(tester, ['Deleted by its author', 'Two']);
    });
  });

  group('a thread', () {
    testWidgets('is closed and opened again by a founder, who is asked '
        'first', (tester) async {
      app.can = may(close: true);
      app.talk.add(Said('a', 'One'));
      await thread(tester);
      await tester.tap(find.byTooltip('More about this thread'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close this thread'));
      await tester.pumpAndSettle();
      expect(find.text(closeThreadWords), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Close'));
      await tester.pumpAndSettle();
      expect(find.text(closedWords(start)), findsOneWidget);
      expect(field, findsNothing);
      expect(find.text('Reply'), findsNothing);
      expect(find.byTooltip('React'), findsNothing);
      await tester.tap(find.byTooltip('More about this thread'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Reopen this thread'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Reopen'));
      await tester.pumpAndSettle();
      expect(field, findsOneWidget);
      expectPlainWords(tester);
    });

    testWidgets('has no such menu for anyone else', (tester) async {
      app.can = may();
      await thread(tester);
      expect(find.byTooltip('More about this thread'), findsNothing);
    });

    testWidgets('says why she can\'t write, in place of the field', (
      tester,
    ) async {
      for (final (can, words) in [
        (
          may(left: 0, aDay: 10, text: false),
          dayFullWords(10, app.can.dayEndsMs),
        ),
        (
          may(active: false),
          refusedWords(
            CommunityNoReply.notActive,
            community: 'Gardeners',
            aDay: 100,
          ),
        ),
      ]) {
        app.can = can;
        await thread(tester);
        expect(find.text(words), findsOneWidget);
        expect(field, findsNothing);
        expectPlainWords(tester);
      }
      expect(find.text('Open it'), findsOneWidget, reason: 'to resume it');
    });

    testWidgets('whose post its author took out still takes replies', (
      tester,
    ) async {
      app
        ..can = may()
        ..gone = CommunityNotShown.withdrawn
        ..talk.add(Said('a', 'One'));
      await thread(tester);
      expect(
        find.text('Original post taken out of Gardeners by its author'),
        findsOneWidget,
      );
      await write(tester, 'Pity');
      expect(app.written, [(null, 'Pity')]);
    });
  });

  group('away from her node', () {
    setUp(() => app.can = may());

    testWidgets('nothing can be sent, and what she writes is kept', (
      tester,
    ) async {
      app.talk.add(Said('a', 'Mine are still green'));
      await thread(tester);
      await tester.tap(find.text('Reply').at(1));
      await tester.pumpAndSettle();
      node.reachability = Reachability.offline;
      // As the app tells its screens.
      node.notifyListeners();
      await tester.pumpAndSettle();
      expect(find.text(notNowWords), findsOneWidget);
      await tester.enterText(field, 'Is it the nights?');
      await tester.pump(const Duration(seconds: 1));
      expect(canSend(tester), false);
      expectPlainWords(tester);

      // The phone stops the app, and she comes back with her node there.
      node.dispose();
      node = open();
      await thread(tester);
      expect(typed(tester), 'Is it the nights?');
      expect(find.text('Answering Bob: Mine are still green'), findsOneWidget);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(app.written, [('a', 'Is it the nights?')]);
      await thread(tester);
      expect(typed(tester), '');
    });

    testWidgets('a draft is kept when she leaves the page at once', (
      tester,
    ) async {
      await thread(tester);
      await tester.enterText(field, 'Half a thou');
      await tester.pumpWidget(const SizedBox());
      await thread(tester);
      expect(typed(tester), 'Half a thou');
    });
  });
}
