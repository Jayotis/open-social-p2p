import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/communities.dart';
import 'package:osp_app/community_membership.dart';
import 'package:osp_app/screens/subscriptions_screen.dart';
import 'package:osp_app/screens/suggested_writers_screen.dart';

import 'subscriptions_fixture.dart';

/// Kim, a member of Gardeners as [role].
CommunityMembership _member({
  MemberRole role = MemberRole.reader,
  bool vouching = true,
  List<WriterOffer> offers = const [],
}) => CommunityMembership(
  standing: MembershipStanding.member,
  role: role,
  vouching: vouching,
  offers: offers,
);

/// Bob's offer to her to be a Writer, open until 09:00 on 24 December.
final _bobs = WriterOffer(
  recognition: 'bobs-offer',
  openUntil: DateTime(2026, 12, 24, 9),
  moderatorName: 'Bob',
);

void main() {
  late FakeNode node;
  late bool online;
  late Communities communities;

  setUp(() {
    node = FakeNode();
    online = true;
    communities = Communities(node, online: () => online, now: () => testNow);
  });
  tearDown(() => communities.dispose());

  /// Gardeners' page, with her membership as [membership].
  Future<void> page(
    WidgetTester tester,
    CommunityMembership? membership, {
    SubscriptionState state = SubscriptionState.active,
    bool member = true,
  }) async {
    node.subs = [
      subscription(state: state, member: member, membership: membership),
    ];
    await communities.refresh();
    await show(
      tester,
      SubscriptionScreen(communities: communities, id: 'gardeners'),
    );
  }

  Future<void> reaches(WidgetTester tester, bool now) async {
    online = now;
    node.offline = !now;
    communities.reachabilityChanged();
    await tester.pump();
    await tester.pump();
  }

  /// The next time an open screen reads the node by itself.
  Future<void> nextRead(WidgetTester tester) async {
    await tester.pump(const Duration(seconds: 10));
    await tester.pump();
    await tester.pump();
  }

  group('the words', () {
    String words(CommunityMembership m, {bool paused = false}) =>
        membershipWords(
          m,
          community: 'Gardeners',
          paused: paused,
          now: testNow,
        );
    final march = DateTime(2026, 3, 3, 15);
    final tomorrow = DateTime(2026, 12, 17, 9);

    test('are those ADR 0048 gives, for a member, a lapse and an unknown', () {
      expect(
        words(_member()),
        "You're a Reader in Gardeners. Your membership renews on its own "
        'while your node keeps helping.',
      );
      expect(
        words(
          CommunityMembership(
            standing: MembershipStanding.lapsed,
            since: march,
          ),
        ),
        'Your membership lapsed on 3 March. It comes back on its own when '
        'your node has helped other members again.',
      );
      expect(
        words(const CommunityMembership(standing: MembershipStanding.pending)),
        'Checking your membership…',
      );
      expect(vouchingTitle, 'Vouch for members whose nodes help yours');
      expect(
        vouchingWords(_member()),
        'Your vouches are public; what your node received stays private.',
      );
      expect(
        offerWords('Bob', 'Gardeners'),
        'Bob recognized you as a Writer in Gardeners. Accept?',
      );
    });

    test('name what she is, and what comes back with a lapsed membership', () {
      for (final (role, word) in [
        (MemberRole.reader, 'Reader'),
        (MemberRole.writer, 'Writer'),
        (MemberRole.moderator, 'Moderator'),
        (MemberRole.founder, 'Founder'),
      ]) {
        expect(
          words(_member(role: role)),
          startsWith("You're a $word in Gardeners."),
        );
      }
      String lapsedAs(MemberRole? role) => words(
        CommunityMembership(
          standing: MembershipStanding.lapsed,
          since: march,
          role: role,
        ),
      );
      expect(lapsedAs(MemberRole.reader), lapsedAs(null));
      expect(
        lapsedAs(MemberRole.writer),
        endsWith("You'll be a Writer again when it does."),
      );
      expect(
        lapsedAs(MemberRole.moderator),
        endsWith(
          "You're still a Moderator, and can act as one again when it does.",
        ),
      );
    });

    test('say that it lapsed, and that her node no longer has the date', () {
      const lapsed = CommunityMembership(
        standing: MembershipStanding.lapsed,
        role: MemberRole.writer,
      );
      expect(
        words(lapsed),
        'Your membership lapsed, and your node no longer has the date. It '
        'comes back on its own when your node has helped other members again. '
        "You'll be a Writer again when it does.",
      );
      expect(
        words(lapsed, paused: true),
        startsWith(
          'Your membership lapsed, and your node no longer has the date. It '
          'can come back once you resume the community',
        ),
      );
      expect(
        membershipLine(lapsed, paused: false, now: testNow),
        'Your membership lapsed',
      );
    });

    test('say when she is a member again after leaving, if she will be', () {
      CommunityMembership left({DateTime? again}) => CommunityMembership(
        standing: MembershipStanding.withdrawn,
        since: march,
        again: again,
      );
      expect(
        words(left(again: tomorrow)),
        'You left on 3 March, and coming back takes at least 24 hours. '
        "You'll be a member again from 09:00 tomorrow.",
      );
      // Her node sees to it a few minutes after that.
      expect(
        words(left(again: testNow.subtract(const Duration(minutes: 1)))),
        endsWith("You'll be a member again in a few minutes."),
      );
      expect(
        words(left()),
        "You left on 3 March, so you're not a member now. Your membership "
        'comes back on its own when your node has helped other members again.',
      );
      expect(
        words(
          const CommunityMembership(standing: MembershipStanding.restricted),
        ),
        "Your membership in Gardeners is restricted, so you can't act as a "
        "member there now. You're still subscribed.",
      );
      expect(
        words(const CommunityMembership(standing: MembershipStanding.never)),
        "You're not a member of Gardeners yet. Membership comes on its own, "
        "when your node has helped other members and they've vouched for you.",
      );
    });

    test('while a community is paused, promise nothing her node is not '
        'doing', () {
      expect(
        words(_member(), paused: true),
        "You're a Reader in Gardeners. Your membership doesn't renew while "
        'the community is paused.',
      );
      for (final standing in MembershipStanding.values) {
        final paused = words(
          CommunityMembership(standing: standing, since: march),
          paused: true,
        );
        expect(paused, isNot(contains('on its own')), reason: '$standing');
        expect(paused, isNot(contains('Checking')), reason: '$standing');
      }
      // In the list, neither. The page has why it isn't checked.
      const unread = CommunityMembership(standing: MembershipStanding.pending);
      String? line({required bool paused}) =>
          membershipLine(unread, paused: paused, now: testNow);
      expect(line(paused: true), isNull);
      expect(line(paused: false), 'Checking your membership…');
      // Leaving's 24 hours pass whether or not it's paused.
      expect(
        words(
          CommunityMembership(
            standing: MembershipStanding.withdrawn,
            again: tomorrow,
          ),
          paused: true,
        ),
        endsWith("You'll be a member again from 09:00 tomorrow."),
      );
    });

    test('never rank her, count anything or say how far along she is', () {
      final said = <String>[
        ...membershipExplained,
        ...stopWritingWords,
        ...recognizeWords,
        suggestedWords,
        for (final standing in MembershipStanding.values)
          for (final role in [null, ...MemberRole.values])
            for (final vouching in [true, false])
              for (final paused in [true, false]) ...[
                words(
                  CommunityMembership(
                    standing: standing,
                    role: role,
                    vouching: vouching,
                  ),
                  paused: paused,
                ),
                vouchingWords(
                  CommunityMembership(standing: standing, vouching: vouching),
                ),
                ?membershipLine(
                  CommunityMembership(standing: standing, role: role),
                  paused: paused,
                  now: testNow,
                ),
              ],
        for (final nominators in [0, 1, 2, 40])
          suggestionWords(
            WriterSuggestion(identity: 'kims', nominators: nominators),
            now: testNow,
          ),
      ];
      for (final text in said) {
        expect(dishonestWords.hasMatch(text), isFalse, reason: text);
      }
      // The only numbers are the rules' own: a vouch's 30 days, an offer's
      // 14, and two members' vouches.
      final numbers = {
        for (final text in said)
          for (final m in RegExp(r'\d+').allMatches(text)) m.group(0),
      };
      expect(numbers, {'30', '14'});
    });

    test('how many suggested someone is never said, only that it is more '
        'than one', () {
      String said(int nominators) => suggestionWords(
        WriterSuggestion(identity: 'kims', nominators: nominators),
        now: testNow,
      );
      expect(said(0), isEmpty);
      expect(said(1), 'A member suggested them');
      expect(said(2), 'More than one member suggested them');
      expect(said(30), said(2));
    });
  });

  group('her membership on a community\'s page', () {
    testWidgets('says where she stands, with the switch and what membership '
        'is', (tester) async {
      await page(tester, _member());
      expect(find.textContaining("You're a Reader in Gardeners."), findsOne);
      expect(find.text(vouchingTitle), findsOne);
      expect(tester.widget<Switch>(find.byType(Switch)).value, isTrue);
      // A Reader has nothing to give up, and no list to look at.
      expect(find.text('Stop being a Writer'), findsNothing);
      expect(find.text('Suggested Writers'), findsNothing);
      expect(find.text(membershipExplained.first), findsNothing);
      await tap(tester, 'How membership works');
      for (final line in membershipExplained) {
        expect(find.text(line), findsOne);
      }
      // No bar, and nothing else that shows how far along she is.
      expect(find.byType(LinearProgressIndicator), findsNothing);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expectHonestWords(tester);
      expect(node.sent, isEmpty);
    });

    testWidgets('an older node says nothing of it, and neither does the app', (
      tester,
    ) async {
      await page(tester, null);
      expect(find.text('Active'), findsOne);
      expect(find.text('Membership'), findsNothing);
      expect(find.byType(Switch), findsNothing);
      expect(find.text('How membership works'), findsNothing);
    });

    testWidgets('follows the node by itself', (tester) async {
      await page(
        tester,
        const CommunityMembership(standing: MembershipStanding.pending),
      );
      expect(find.text('Checking your membership…'), findsOne);
      node.subs = [subscription(member: true, membership: _member())];
      await nextRead(tester);
      expect(find.text('Checking your membership…'), findsNothing);
      expect(find.textContaining("You're a Reader in Gardeners."), findsOne);
    });

    testWidgets('the vouching switch turns once the node has done it', (
      tester,
    ) async {
      await page(tester, _member());
      bool on() => tester.widget<Switch>(find.byType(Switch)).value;
      node.hold = Completer<void>();
      await tester.tap(find.byType(Switch));
      await tester.pump();
      expect(node.sent, ['vouching gardeners false']);
      expect(on(), isTrue);
      expect(find.text('Waiting for your node…'), findsOne);
      node.hold!.complete();
      node.hold = null;
      await turn(tester);
      expect(on(), isFalse);
      expect(
        find.textContaining("your node's earlier vouches count until"),
        findsOne,
      );

      // One the node refuses stays as it was, and she's told why.
      node.refuse =
          "your node doesn't know this request yet; update your "
          'node to use it';
      await tester.tap(find.byType(Switch));
      await turn(tester);
      expect(on(), isFalse);
      expect(find.textContaining('Not changed: '), findsOne);
      expect(find.textContaining('update your node'), findsOne);

      node.refuse = null;
      node.sent.clear();
      await reaches(tester, false);
      await tester.tap(find.byType(Switch), warnIfMissed: false);
      await turn(tester);
      expect(node.sent, isEmpty, reason: 'nothing is sent, nothing is queued');
      expect(find.textContaining('This is what it last read'), findsOne);
    });

    testWidgets("someone who isn't a member yet can set it, and reads when "
        'it counts', (tester) async {
      await page(
        tester,
        const CommunityMembership(standing: MembershipStanding.never),
        member: false,
      );
      expect(
        find.textContaining("Your node vouches while you're a member."),
        findsOne,
      );
      await tester.tap(find.byType(Switch));
      await turn(tester);
      expect(node.sent, ['vouching gardeners false']);
    });
  });

  group('an offer to be a Writer', () {
    testWidgets('comes first, says what accepting does, and makes her a '
        'Writer once the node says so', (tester) async {
      await page(tester, _member(offers: [_bobs]));
      final offer = find.text(
        'Bob recognized you as a Writer in Gardeners. Accept?',
      );
      expect(offer, findsOne);
      expect(find.text(writerWords), findsOne);
      expect(
        find.text(
          'Accepting is public, and you can stop being a Writer at any time. '
          "The offer is open until 09:00 on 24 December. If you don't want "
          'it, leave it: it runs out by itself.',
        ),
        findsOne,
      );
      double top(Finder of) => tester.getTopLeft(of).dy;
      expect(top(offer), lessThan(top(find.text('Active'))));
      expectHonestWords(tester);

      node.hold = Completer<void>();
      await tap(tester, 'Accept');
      expect(node.sent, ['accept gardeners bobs-offer']);
      // Not before the node says so, and not twice.
      expect(find.textContaining("You're a Reader in Gardeners."), findsOne);
      expect(canTap(tester, 'Accept'), isFalse);
      node.hold!.complete();
      node.hold = null;
      await turn(tester);
      expect(find.text('Accept'), findsNothing);
      expect(find.textContaining("You're a Writer in Gardeners."), findsOne);
      expect(find.text('Stop being a Writer'), findsOne);
    });

    testWidgets('that ran out meanwhile says so when she accepts it', (
      tester,
    ) async {
      await page(tester, _member(offers: [_bobs]));
      node.refuse =
          "that offer isn't open: it ran out, was answered, or "
          'ended when you left';
      // The node has dropped it from the list by then.
      node.subs = [subscription(member: true, membership: _member())];
      await tap(tester, 'Accept');
      expect(find.textContaining('Not changed: '), findsOne);
      expect(find.textContaining('it ran out'), findsOne);
      await nextRead(tester);
      expect(find.text('Accept'), findsNothing);
      expect(find.textContaining("You're a Reader in Gardeners."), findsOne);
    });

    testWidgets("can't be accepted while the community is paused or the node "
        'is out of reach', (tester) async {
      await page(
        tester,
        _member(offers: [_bobs]),
        state: SubscriptionState.paused,
      );
      expect(find.text(offerPausedWords), findsOne);
      expect(canTap(tester, 'Accept'), isFalse);

      await page(tester, _member(offers: [_bobs]));
      expect(find.text(offerPausedWords), findsNothing);
      expect(canTap(tester, 'Accept'), isTrue);
      await reaches(tester, false);
      expect(canTap(tester, 'Accept'), isFalse);
      expect(node.sent, isEmpty);
    });

    testWidgets('from a moderator without a name, to someone whose '
        'membership lapsed', (tester) async {
      await page(
        tester,
        CommunityMembership(
          standing: MembershipStanding.lapsed,
          offers: [
            WriterOffer(recognition: 'an-offer', openUntil: _bobs.openUntil),
          ],
        ),
      );
      expect(
        find.text(
          'A moderator recognized you as a Writer in Gardeners. Accept?',
        ),
        findsOne,
      );
      expect(
        find.textContaining('It counts once your membership is back.'),
        findsOne,
      );
    });

    for (final text in [1.0, 1.6]) {
      testWidgets('fits a phone, with the rest of the page (text $text)', (
        tester,
      ) async {
        node.subs = [
          subscription(
            member: true,
            membership: _member(role: MemberRole.founder, offers: [_bobs]),
          ),
        ];
        await communities.refresh();
        await showOnPhone(
          tester,
          SubscriptionScreen(communities: communities, id: 'gardeners'),
          text: text,
        );
        expect(inView(find.textContaining('Bob recognized you')), isTrue);
        for (final below in [
          'Accept',
          'Suggested Writers',
          'How membership works',
          'Unsubscribe',
        ]) {
          await tester.scrollUntilVisible(find.text(below), 100);
          await turn(tester);
          expect(inView(find.text(below)), isTrue, reason: below);
        }
        expect(tester.takeException(), isNull);
      });
    }
  });

  group('giving up being a Writer', () {
    testWidgets('asks her first, and leaves her a Reader', (tester) async {
      await page(tester, _member(role: MemberRole.writer));
      await tap(tester, 'Stop being a Writer');
      expect(find.text('Stop being a Writer in Gardeners?'), findsOne);
      for (final line in stopWritingWords) {
        expect(find.text(line), findsOne);
      }
      expectHonestWords(tester);
      await tap(tester, 'Cancel');
      expect(node.sent, isEmpty);

      await tap(tester, 'Stop being a Writer');
      await tap(tester, 'Stop');
      expect(node.sent, ['resign gardeners']);
      expect(find.textContaining("You're a Reader in Gardeners."), findsOne);
      expect(find.text('Stop being a Writer'), findsNothing);
    });

    testWidgets("is for a Writer: a moderator's office isn't given up here", (
      tester,
    ) async {
      for (final role in MemberRole.values) {
        await page(tester, _member(role: role));
        expect(
          find.text('Stop being a Writer'),
          role == MemberRole.writer ? findsOne : findsNothing,
          reason: '$role',
        );
      }
    });

    testWidgets('leaving tells a Writer that it ends that too, and a Reader '
        'nothing of it', (tester) async {
      const public =
          "You're a member here, so leaving is public: your node signs a "
          "withdrawal other members' nodes will see. Rejoining takes at least "
          '24 hours.';
      const ends =
          "It also ends your being a Writer: if you rejoin, it's as a Reader.";
      await page(tester, _member(role: MemberRole.writer));
      await tap(tester, 'Unsubscribe');
      expect(find.text(public), findsOne);
      expect(find.text(ends), findsOne);
      expectHonestWords(tester);
      await tap(tester, 'Cancel');

      await page(tester, _member());
      await tap(tester, 'Unsubscribe');
      expect(find.text(public), findsOne);
      expect(find.textContaining('It also ends'), findsNothing);
      await tap(tester, 'Cancel');
      expect(node.sent, isEmpty);
    });

    testWidgets('leaving is public too once her membership lapsed, and nothing '
        'says that she is a member, or a Writer', (tester) async {
      const public =
          "You've been a member here, so leaving is public: your node signs a "
          "withdrawal members' nodes will see. Rejoining takes at least 24 "
          'hours.';
      const asReader = "if you rejoin, it's as a Reader.";
      for (final (role, more) in [
        (MemberRole.reader, null),
        (MemberRole.writer, "You won't be a Writer again either: $asReader"),
        // The office she still holds, as her page says.
        (MemberRole.founder, 'It also ends your being a Founder: $asReader'),
      ]) {
        // Also when her node no longer has the date.
        for (final since in [DateTime(2026, 11, 3), null]) {
          await page(
            tester,
            CommunityMembership(
              standing: MembershipStanding.lapsed,
              since: since,
              role: role,
            ),
          );
          await tap(tester, 'Unsubscribe');
          expect(find.text(public), findsOne);
          expect(find.textContaining("You're a member"), findsNothing);
          expect(
            find.textContaining(asReader),
            findsExactly(more == null ? 0 : 1),
          );
          if (more != null) expect(find.text(more), findsOne);
          expectHonestWords(tester);
          await tap(tester, 'Cancel');
        }
      }
      expect(node.sent, isEmpty);
    });
  });

  group('suggested Writers', () {
    const id = 'b0b5b0b5b0b5b0b5';
    setUp(() {
      node.suggested = [
        const WriterSuggestion(
          identity: 'alices',
          name: 'Alice',
          nominators: 3,
          servedHere: true,
        ),
        const WriterSuggestion(identity: id, servedHere: true),
      ];
    });

    testWidgets('are for a moderator to look at, and nobody else', (
      tester,
    ) async {
      for (final role in MemberRole.values) {
        await page(tester, _member(role: role));
        expect(
          find.text('Suggested Writers'),
          role == MemberRole.moderator || role == MemberRole.founder
              ? findsOne
              : findsNothing,
          reason: '$role',
        );
      }
      await tap(tester, 'Suggested Writers');
      expect(find.byType(SuggestedWritersScreen), findsOne);
      expect(find.text('Gardeners'), findsOne);
      expect(find.text(suggestedWords), findsOne);
      expect(find.text('Alice'), findsOne);
      expect(
        find.text(
          'More than one member suggested them\nTheir node helped yours',
        ),
        findsOne,
      );
      // Someone without a name is told apart by the start of their identity.
      expect(find.text('No name (b0b5b0b5b0)'), findsOne);
      expect(find.text('Their node helped yours'), findsOne);
      expect(find.textContaining('3'), findsNothing);
      expectHonestWords(tester);
      expect(node.sent, isEmpty);
    });

    testWidgets('recognizing one asks first, and then says that an offer is '
        'open', (tester) async {
      await page(tester, _member(role: MemberRole.founder));
      await tap(tester, 'Suggested Writers');
      await tester.tap(find.widgetWithText(OutlinedButton, 'Recognize').first);
      await turn(tester);
      expect(find.text('Recognize Alice as a Writer?'), findsOne);
      for (final line in recognizeWords) {
        expect(find.text(line), findsOne);
      }
      expectHonestWords(tester);
      await tap(tester, 'Cancel');
      expect(node.sent, isEmpty);

      await tester.tap(find.widgetWithText(OutlinedButton, 'Recognize').first);
      await turn(tester);
      await tester.tap(find.widgetWithText(TextButton, 'Recognize'));
      await turn(tester);
      expect(node.sent, ['recognize gardeners alices']);
      expect(find.textContaining('Offered: they can accept until'), findsOne);
      // The other can still be recognized.
      expect(find.widgetWithText(OutlinedButton, 'Recognize'), findsOne);

      node.refuse = 'they left this community';
      await tester.tap(find.widgetWithText(OutlinedButton, 'Recognize'));
      await turn(tester);
      expect(find.text('Recognize this Reader as a Writer?'), findsOne);
      await tester.tap(find.widgetWithText(TextButton, 'Recognize'));
      await turn(tester);
      expect(find.textContaining('Not recognized: '), findsOne);
      expect(find.textContaining('they left this community'), findsOne);
    });

    testWidgets('say when nobody is, follow the node, and wait for it', (
      tester,
    ) async {
      final alice = node.suggested.first;
      node.suggested = [];
      await page(tester, _member(role: MemberRole.moderator));
      await tap(tester, 'Suggested Writers');
      expect(find.text(nobodySuggestedWords), findsOne);
      node.suggested = [alice];
      await nextRead(tester);
      expect(find.text(nobodySuggestedWords), findsNothing);
      expect(find.text('Alice'), findsOne);

      await reaches(tester, false);
      expect(find.textContaining('This is what it last read'), findsOne);
      expect(find.text('Alice'), findsOne);
      expect(canTap(tester, 'Recognize'), isFalse);
      await reaches(tester, true);
      expect(canTap(tester, 'Recognize'), isTrue);
      expect(node.sent, isEmpty);

      // She isn't a moderator any more, say.
      node.noSuggestions = 'only a moderator can see who is suggested';
      await nextRead(tester);
      expect(find.textContaining("Couldn't read the list: "), findsOne);
      expect(find.textContaining('only a moderator can see'), findsOne);
      expect(find.text('Alice'), findsNothing);
    });
  });

  group('the list', () {
    /// What's under the community [name] in the list.
    String says(WidgetTester tester, String name) {
      final tile = tester.widget<ListTile>(find.widgetWithText(ListTile, name));
      return (tile.subtitle! as Text).data!;
    }

    testWidgets('says in a line where she stands in each, and that an offer '
        'waits', (tester) async {
      node.subs = [
        subscription(member: true, membership: _member(offers: [_bobs])),
        subscription(
          id: 'birds',
          name: 'Birds',
          membership: CommunityMembership(
            standing: MembershipStanding.withdrawn,
            again: DateTime(2026, 12, 17, 9),
          ),
        ),
        subscription(
          id: 'cooks',
          name: 'Cooks',
          membership: const CommunityMembership(
            standing: MembershipStanding.never,
          ),
        ),
        // From an older node, which doesn't say.
        subscription(id: 'old', name: 'Old'),
        // Being checked still, so nothing of her is known there.
        subscription(
          id: 'new',
          name: 'New',
          state: SubscriptionState.checking,
          check: const CommunityCheck(id: 'new', left: Duration(minutes: 9)),
          membership: const CommunityMembership(
            standing: MembershipStanding.pending,
          ),
        ),
      ];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(says(tester, 'Gardeners').split('\n').sublist(1, 3), [
        "You're a Reader",
        offerWaitsWords,
      ]);
      expect(
        says(tester, 'Birds'),
        contains("You'll be a member again from 09:00 tomorrow"),
      );
      expect(says(tester, 'Cooks'), contains('Not a member yet'));
      expect(says(tester, 'Old').toLowerCase(), isNot(contains('member')));
      expect(says(tester, 'New').toLowerCase(), isNot(contains('member')));
      expect(find.text('Communities you left'), findsNothing);
      expectHonestWords(tester);
    });

    testWidgets('tells of a leaving the others may not all know of, and '
        'whether any node confirmed it, until the node is done with it', (
      tester,
    ) async {
      const said = {
        ('Birds', LeavingState.delivering, 0):
            'No other node has confirmed your leaving yet. Your node goes on '
            'sending it.',
        ('Cooks', LeavingState.delivering, 2):
            'Your leaving has reached the community. Your node goes on '
            'sending it until 3 nodes have confirmed it, for 30 days at most.',
        ('Walks', LeavingState.gaveUp, 0):
            "Your leaving couldn't be delivered: no other node confirmed it "
            "in 30 days. It'll go out if you subscribe again.",
        ('Chess', LeavingState.gaveUp, 1):
            'Your leaving reached the community, though fewer than 3 nodes '
            "confirmed it in 30 days. There's nothing you need to do.",
        ('Boats', LeavingState.unsettled, 0):
            "Your leaving isn't settled: a membership record signed on "
            "another of your devices hasn't reached this node. If you "
            "subscribe again, it's settled once that record is here.",
      };
      node.leavings = [
        for (final (name, state, confirmed) in said.keys)
          CommunityLeaving(
            id: name.toLowerCase(),
            name: name,
            state: state,
            confirmed: confirmed,
          ),
      ];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.text('Communities you left'), findsOne);
      for (final MapEntry(key: (name, _, _), value: words) in said.entries) {
        expect(says(tester, name), words);
      }
      expectHonestWords(tester);

      node.leavings = [];
      await nextRead(tester);
      expect(find.text('Communities you left'), findsNothing);
      expect(find.text('Birds'), findsNothing);
    });
  });

  test("what keeps a member's records from counting has its own words, and "
      'says that waiting is all there is to do', () {
    final s = subscription();
    expect(
      conditionWords(CommunityCondition.earlierLeavingUnsettled, s),
      "Your earlier leaving isn't settled: a membership record signed on "
      "another of your devices hasn't reached this node",
    );
    expect(
      conditionWords(CommunityCondition.membershipRecordsNotBack, s),
      "Your own membership records aren't all back on this node",
    );
    for (final c in [
      CommunityCondition.earlierLeavingUnsettled,
      CommunityCondition.membershipRecordsNotBack,
    ]) {
      expect(conditionRemedy(c), startsWith('Nothing to do but wait.'));
      expect(conditionRemedy(c), contains('vouches for nobody'));
    }
  });
}
