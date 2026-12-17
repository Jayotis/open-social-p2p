import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/communities.dart';
import 'package:osp_app/screens/community_budget_screen.dart';
import 'package:osp_app/screens/subscribe_sheet.dart';
import 'package:osp_app/screens/subscriptions_screen.dart';

import 'plain_words.dart';

const _gb = 1024 * 1024 * 1024;
const _mbBytes = 1024 * 1024;

/// A day in 2026 the tests call now.
final _now = DateTime.utc(2026, 12, 16, 12);

int _daysAgo(int days) =>
    _now.subtract(Duration(days: days)).millisecondsSinceEpoch;

CommunitySubscription _sub({
  String id = 'gardeners',
  String name = 'Gardeners',
  SubscriptionState state = SubscriptionState.active,
  CatchUp? catchUp,
  int heldBytes = 0,
  int files = 0,
  int recordsBytes = 0,
  int shareBytes = 5 * _gb,
  int? limitMb,
  int days = 21,
  List<CommunityCondition> conditions = const [],
  bool member = false,
}) => CommunitySubscription(
  id: id,
  name: name,
  state: state,
  sinceMs: _daysAgo(days),
  catchUp: catchUp,
  heldBytes: heldBytes,
  files: files,
  recordsBytes: recordsBytes,
  shareBytes: shareBytes,
  limitMb: limitMb,
  conditions: conditions,
  recognizedMember: member,
);

CommunitySubscription _as(
  CommunitySubscription s, {
  SubscriptionState? state,
  int? limitMb,
  bool noLimit = false,
}) => CommunitySubscription(
  id: s.id,
  name: s.name,
  state: state ?? s.state,
  sinceMs: s.sinceMs,
  catchUp: s.catchUp,
  heldBytes: s.heldBytes,
  files: s.files,
  recordsBytes: s.recordsBytes,
  shareBytes: s.shareBytes,
  limitMb: noLimit ? null : limitMb ?? s.limitMb,
  conditions: s.conditions,
  recognizedMember: s.recognizedMember,
);

/// Kim's node, with fixed answers: it keeps what she changes, as the node
/// does, and can be out of reach, slow to answer, or refusing.
class FakeNode implements CommunityNode {
  List<CommunitySubscription> subs = [];
  int budgetMb = 10 * 1024;
  int countedBytes = 0;
  bool underFloor = false;
  int? diskFreeBytes = 40 * _gb;

  /// The phone can't reach it.
  bool offline = false;

  /// Set, it refuses every change with this.
  String? refuse;

  /// Set, a change isn't answered until this completes.
  Completer<void>? hold;

  /// The changes it was sent, in order.
  final sent = <String>[];

  /// How many times its list was read.
  int lists = 0;

  Future<void> _take(String change) async {
    if (offline) throw Exception('the node is out of reach');
    sent.add(change);
    await hold?.future;
    if (refuse != null) throw Exception(refuse);
  }

  void _set(
    String id,
    CommunitySubscription Function(CommunitySubscription) f,
  ) {
    subs = [for (final s in subs) s.id == id ? f(s) : s];
  }

  @override
  Future<List<CommunitySubscription>> subscriptions() async {
    if (offline) throw Exception('the node is out of reach');
    lists++;
    return List.of(subs);
  }

  @override
  Future<CommunityBudget> budget() async {
    if (offline) throw Exception('the node is out of reach');
    return CommunityBudget(
      budgetMb: budgetMb,
      countedBytes: countedBytes,
      underFloor: underFloor,
      diskFreeBytes: diskFreeBytes,
    );
  }

  @override
  Future<CommunitySubscription> subscribe(String code) async {
    await _take('subscribe $code');
    final s = _sub(
      id: code,
      name: 'Gardeners',
      state: SubscriptionState.checking,
      days: 0,
    );
    subs = [...subs, s];
    return s;
  }

  @override
  Future<void> pause(String id) async {
    await _take('pause $id');
    _set(id, (s) => _as(s, state: SubscriptionState.paused));
  }

  @override
  Future<void> resume(String id) async {
    await _take('resume $id');
    _set(id, (s) => _as(s, state: SubscriptionState.active));
  }

  @override
  Future<void> unsubscribe(String id) async {
    await _take('unsubscribe $id');
    subs = [
      for (final s in subs)
        if (s.id != id) s,
    ];
  }

  @override
  Future<void> addContact(String id, String code) => _take('contact $id $code');

  @override
  Future<void> setLimit(String id, int? megabytes) async {
    await _take('limit $id $megabytes');
    _set(id, (s) => _as(s, limitMb: megabytes, noLimit: megabytes == null));
  }

  @override
  Future<void> setBudget(int megabytes) async {
    await _take('budget $megabytes');
    budgetMb = megabytes;
  }
}

/// Words no screen of these may use (Doc 44): nothing ranks, scores or
/// compares, promises safety or anonymity, or measures how much a node is
/// on; and a counted figure is never called disk use.
final _forbidden = RegExp(
  r'\b(rank(ed|ing|s)?|scores?|uptime|progress|leaderboard|safe(ly)?|'
  r'backed up|preserved?|anonymous|anonymity|disk used?|used on (the|your) '
  r'disk)\b|nobody can tell|nothing is signed',
  caseSensitive: false,
);

List<String> _shown(WidgetTester tester) => [
  for (final w in tester.widgetList<RichText>(find.byType(RichText)))
    w.text.toPlainText(),
];

void _expectHonestWords(WidgetTester tester) {
  expectPlainWords(tester);
  final found = [
    for (final text in _shown(tester))
      if (_forbidden.hasMatch(text)) text,
  ];
  expect(found, isEmpty, reason: 'words these screens must not use');
}

void main() {
  late FakeNode node;
  late bool online;
  late Communities communities;

  setUp(() {
    node = FakeNode();
    online = true;
    communities = Communities(node, online: () => online, now: () => _now);
  });
  tearDown(() => communities.dispose());

  Future<void> show(WidgetTester tester, Widget screen) async {
    // A tall phone, so a whole screen is built and can be read.
    tester.view.physicalSize = const Size(1080, 6000);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(home: screen));
    await tester.pump();
    await tester.pump();
  }

  group('the subscribe sheet', () {
    // Doc 44, R1: the sentences as the requirements give them.
    const lines = [
      "Your node keeps part of this community's posts and media, and sends "
          'them to other subscribers.',
      'It works while your phone is off. Your node is meant to stay on all '
          'the time.',
      "It uses your node's storage, up to your community budget (10.0 GB), "
          'shared with your other communities.',
      "It uses your node's upload, within the limits you set for it.",
      'You can pause or leave at any time, and it takes effect at once.',
      "Taking part can be seen, and it's tied to your public identity. The "
          'nodes yours works with can learn that your node carries this '
          "community, and which of its new posts' files it holds.",
      'The nodes of people whose files your node holds are told that it '
          'holds them.',
      'What you open yourself is asked for separately from that automatic '
          'work, and is never announced. That makes it harder to tie to '
          "you. It doesn't make it impossible.",
      "Your node signs some records with your identity, on its own. If two "
          "members' nodes vouch for yours because it helped them, you "
          'become a member. Those vouchers are public and name you.',
      'As a member, your node vouches for members whose nodes help yours. '
          'Those vouches are public. What your node received stays private.',
      "If you've become a member, leaving is public: your node signs a "
          "withdrawal other members' nodes will see.",
      'None of that is a post. Nothing is published as content under your '
          'name unless you post it.',
    ];

    testWidgets('says every line, and the button comes after them all', (
      tester,
    ) async {
      await show(
        tester,
        SubscribeSheet(communities: communities, code: 'gardeners'),
      );
      for (final line in lines) {
        expect(find.text(line), findsOne, reason: line);
      }
      final button = tester.getTopLeft(find.text('Subscribe')).dy;
      for (final line in lines) {
        expect(
          tester.getBottomLeft(find.text(line)).dy,
          lessThan(button),
          reason: 'the button comes after: $line',
        );
      }
      _expectHonestWords(tester);
      // Reading it asked the node for nothing but its state.
      expect(node.sent, isEmpty);
    });

    testWidgets('leaves out the line on telling authors when the node '
        "doesn't", (tester) async {
      await show(
        tester,
        SubscribeSheet(
          communities: communities,
          code: 'gardeners',
          tellsAuthors: false,
        ),
      );
      expect(find.text(subscribeTellsAuthors), findsNothing);
      expect(find.text(subscribeSeen), findsOne);
    });

    testWidgets('shows Checking, then that it is subscribed, only as the '
        'node says so', (tester) async {
      node.hold = Completer<void>();
      await show(
        tester,
        SubscribeSheet(communities: communities, code: 'gardeners'),
      );
      await tester.tap(find.text('Subscribe'));
      await tester.pump();
      // Sent, and not answered: nothing says it's done.
      expect(node.sent, ['subscribe gardeners']);
      expect(find.text('Asking your node…'), findsOne);
      expect(find.textContaining('Subscribed'), findsNothing);

      node.hold!.complete();
      node.hold = null;
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('Checking: your node is reading'), findsOne);
      expect(find.textContaining('at most 10 minutes'), findsOne);
      expect(find.textContaining('Subscribed'), findsNothing);

      // The node finishes its check.
      node._set('gardeners', (s) => _as(s, state: SubscriptionState.active));
      await tester.pump(const Duration(seconds: 5));
      await tester.pump();
      expect(find.text('Subscribed. Your node has started.'), findsOne);
      expect(find.text('Done'), findsOne);
    });

    testWidgets('says so when the check fails, and that nothing was kept', (
      tester,
    ) async {
      await show(
        tester,
        SubscribeSheet(communities: communities, code: 'gardeners'),
      );
      await tester.tap(find.text('Subscribe'));
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('Checking'), findsOne);
      // Nobody answered within the node's time: it dropped the subscription.
      node.subs = [];
      await tester.pump(const Duration(seconds: 5));
      await tester.pump();
      expect(
        find.textContaining("your node couldn't check this community"),
        findsOne,
      );
      expect(find.textContaining('Nothing was kept on your node'), findsOne);
      expect(find.textContaining('Subscribed.'), findsNothing);
    });

    testWidgets('says why when the node refuses', (tester) async {
      node.refuse = 'that code is for no community';
      await show(
        tester,
        SubscribeSheet(communities: communities, code: 'gardeners'),
      );
      await tester.tap(find.text('Subscribe'));
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('Not subscribed:'), findsOne);
      expect(find.textContaining('that code is for no community'), findsOne);
      expect(node.subs, isEmpty);
    });

    testWidgets("can't be tapped while the node is out of reach, and says "
        'why', (tester) async {
      node.offline = true;
      await show(
        tester,
        SubscribeSheet(communities: communities, code: 'gardeners'),
      );
      expect(find.textContaining("can't reach your node"), findsOne);
      final button = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, 'Subscribe'),
      );
      expect(button.onPressed, isNull);
      await tester.tap(find.text('Subscribe'), warnIfMissed: false);
      await tester.pump();
      expect(node.sent, isEmpty, reason: 'nothing is queued');
    });
  });

  group('subscriptions', () {
    testWidgets('each shows its state, what it holds and its share', (
      tester,
    ) async {
      node.subs = [
        _sub(
          heldBytes: 1288490189,
          files: 340,
          recordsBytes: 38 * _mbBytes,
          shareBytes: 2684354560,
        ),
      ];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.text('Gardeners'), findsOne);
      expect(find.textContaining('Active'), findsOne);
      expect(find.textContaining('1.2 GB in 340 files'), findsOne);

      await tester.tap(find.text('Gardeners'));
      await tester.pumpAndSettle();
      expect(find.text('Active'), findsOne);
      expect(find.text('1.2 GB in 340 files'), findsOne);
      expect(find.text('38.0 MB of posts and records'), findsOne);
      expect(find.text('2.5 GB share'), findsOne);
      expect(find.text('Subscribed 3 weeks ago'), findsOne);
      _expectHonestWords(tester);
    });

    test('the words for each state and each reason it shows nothing', () {
      expect(stateWord(SubscriptionState.checking), 'Checking');
      expect(stateWord(SubscriptionState.active), 'Active');
      expect(stateWord(SubscriptionState.paused), 'Paused');
      expect(catchUpWords(null), isNull);
      expect(catchUpWords(CatchUp.synchronizing), 'Catching up');
      expect(
        catchUpWords(CatchUp.unavailable),
        'Nobody answered just now; still trying',
      );
      expect(
        catchUpWords(CatchUp.outOfDate),
        'Out of date: it needs more room',
      );
      expect(shareWords(_sub(limitMb: 1024)), 'limited to 1.0 GB');
      expect(heldWords(_sub(heldBytes: 2048, files: 1)), '2 KB in 1 file');
      expect(sinceWords(_sub(days: 0), _now), 'Subscribed today');
      expect(sinceWords(_sub(days: 1), _now), 'Subscribed yesterday');
      expect(sinceWords(_sub(days: 9), _now), 'Subscribed 9 days ago');
      expect(sinceWords(_sub(days: 90), _now), 'Subscribed 3 months ago');
    });

    testWidgets('each condition the node names has its words, and what she '
        'can do', (tester) async {
      // Doc 44, R2: the words as the requirements give them.
      const words = {
        CommunityCondition.recordsNeedRoom:
            'Paused: its posts and records need more room than its share',
        CommunityCondition.outOfDate:
            'Out of date: it needs more room to stay up to date',
        CommunityCondition.wantsRoom: 'Wants more room than its share',
        CommunityCondition.recentHistoryOnly:
            'Keeps only recent membership history',
        CommunityCondition.ownPostNoRoom:
            "No room for your post here: this community's share holds only "
            "your own posts and records it can't do without",
        CommunityCondition.diskNearlyFull:
            "Your node's disk is nearly full: community copies were let "
            "go, and nothing is fetched until there's space",
      };
      node.subs = [
        _sub(
          state: SubscriptionState.paused,
          conditions: CommunityCondition.values,
        ),
      ];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      for (final entry in words.entries) {
        expect(find.text(entry.value), findsOne, reason: '${entry.key}');
      }
      // Every condition says something, and what to do about it.
      for (final c in CommunityCondition.values) {
        expect(conditionWords(c), isNotEmpty);
        expect(conditionRemedy(c), isNotEmpty);
      }
      expect(find.text('Free space on your node.'), findsOne);
      _expectHonestWords(tester);
    });

    testWidgets('a subscription catching up says why it shows nothing', (
      tester,
    ) async {
      node.subs = [_sub(catchUp: CatchUp.unavailable)];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      expect(find.text('Nobody answered just now; still trying'), findsOne);
      // With nobody answering, adding a contact is offered up front.
      expect(find.text('Add a contact'), findsOne);
      await tester.tap(find.text('Add a contact'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'osp1contact');
      await tester.pump();
      await tester.tap(find.text('Add'));
      await tester.pumpAndSettle();
      expect(node.sent, ['contact gardeners osp1contact']);
    });

    testWidgets('pausing says what it does, and shows Paused only once the '
        'node answered', (tester) async {
      node.subs = [_sub()];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      await tester.tap(find.text('Pause'));
      await tester.pumpAndSettle();
      expect(find.text('Pause Gardeners?'), findsOne);
      expect(find.text(pauseWords), findsWidgets);

      node.hold = Completer<void>();
      await tester.tap(find.widgetWithText(TextButton, 'Pause'));
      await tester.pump();
      await tester.pump();
      expect(node.sent, ['pause gardeners']);
      expect(find.text('Waiting for your node…'), findsOne);
      expect(find.text('Paused'), findsNothing);

      node.hold!.complete();
      node.hold = null;
      await tester.pumpAndSettle();
      expect(find.text('Paused'), findsOne);
      expect(find.text('Resume'), findsOne);

      await tester.tap(find.text('Resume'));
      await tester.pumpAndSettle();
      expect(node.sent, ['pause gardeners', 'resume gardeners']);
      expect(find.text('Active'), findsOne);
    });

    testWidgets('a change the node refuses says so, and shows what the node '
        'has', (tester) async {
      node.subs = [_sub()];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      node.refuse = 'the node is shutting down';
      await tester.tap(find.text('Pause'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(TextButton, 'Pause'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Not changed'), findsOne);
      expect(find.textContaining('the node is shutting down'), findsOne);
      expect(find.text('Active'), findsOne);
      expect(find.text('Paused'), findsNothing);
    });

    testWidgets('unsubscribing asks the node first, and says what happens', (
      tester,
    ) async {
      node.subs = [_sub()];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      final listsBefore = node.lists;
      await tester.tap(find.text('Unsubscribe'));
      await tester.pumpAndSettle();
      expect(node.lists, greaterThan(listsBefore), reason: 'asked first');
      expect(find.text('Unsubscribe from Gardeners?'), findsOne);
      expect(find.text(unsubscribeWords), findsOne);
      // A plain subscriber: leaving signs nothing public.
      expect(find.text(leavingIsPublicWords), findsNothing);
      expect(node.sent, isEmpty);

      await tester.tap(find.widgetWithText(TextButton, 'Unsubscribe'));
      await tester.pumpAndSettle();
      expect(node.sent, ['unsubscribe gardeners']);
      expect(node.subs, isEmpty);
    });

    testWidgets('a recognized member is told that leaving is public', (
      tester,
    ) async {
      // The phone last read her as a plain subscriber; the node knows
      // better by the time she asks.
      node.subs = [_sub()];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      node.subs = [_sub(member: true)];
      await tester.tap(find.text('Unsubscribe'));
      await tester.pumpAndSettle();
      expect(find.text(unsubscribeWords), findsOne);
      expect(find.text(leavingIsPublicWords), findsOne);
      expect(
        find.textContaining('Rejoining takes at least 24 hours'),
        findsOne,
      );
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(node.sent, isEmpty);
    });

    testWidgets('with the node out of reach it shows the last state, marked, '
        "and Unsubscribe can't be tapped", (tester) async {
      node.subs = [_sub(heldBytes: 5 * _mbBytes, files: 2)];
      await communities.refresh();
      node.offline = true;
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.textContaining("can't reach your node"), findsOne);
      expect(find.textContaining('This is what it last read'), findsOne);
      expect(find.text('Gardeners'), findsOne);

      await tester.tap(find.text('Gardeners'));
      await tester.pumpAndSettle();
      expect(find.textContaining('This is what it last read'), findsOne);
      expect(find.text('5.0 MB in 2 files'), findsOne);
      expect(
        find.textContaining('Unsubscribing waits until it does'),
        findsOne,
      );
      await tester.tap(find.text('Unsubscribe'), warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(find.text('Unsubscribe from Gardeners?'), findsNothing);
      await tester.tap(find.text('Pause'), warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(node.sent, isEmpty, reason: 'nothing is sent, nothing is queued');
    });

    testWidgets('her own limit on a community is under Advanced', (
      tester,
    ) async {
      node.subs = [_sub()];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      expect(find.text('Limit this community'), findsNothing);
      await tester.tap(find.text('Advanced'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Limit this community'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), '500');
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(node.sent, ['limit gardeners 500']);
      expect(find.text('limited to 500 MB'), findsOne);
    });
  });

  group('the community budget', () {
    setUp(() {
      node
        ..subs = [
          _sub(
            heldBytes: 3 * _gb,
            files: 700,
            recordsBytes: 100 * _mbBytes,
            shareBytes: 5 * _gb,
          ),
          _sub(id: 'birds', name: 'Birds', heldBytes: 200 * _mbBytes),
        ]
        ..countedBytes = 3328599654;
    });

    test('the row under Your node', () {
      expect(
        budgetRowWords(
          const CommunityBudget(
            budgetMb: 10 * 1024,
            countedBytes: 3328599654,
            underFloor: false,
          ),
        ),
        'Communities: 3.1 of 10 GB',
      );
    });

    testWidgets('tells counted figures from what the disk has free', (
      tester,
    ) async {
      await show(tester, CommunityBudgetScreen(communities: communities));
      expect(find.text('Budget: 10.0 GB'), findsOne);
      expect(find.text('3.1 GB counted against your budget'), findsOne);
      expect(find.text('On the disk'), findsOne);
      expect(find.text("40.0 GB free on your node's disk"), findsOne);
      expect(
        find.textContaining(
          'community copies are let go and nothing is '
          'fetched',
        ),
        findsOne,
      );
      expect(
        find.textContaining('Files you opened keep their place'),
        findsOne,
      );
      // Each community's figures are counted ones, and say so.
      expect(
        find.textContaining(
          '3.0 GB of media and 100 MB of posts and '
          'records counted',
        ),
        findsOne,
      );
      expect(find.text('Birds'), findsOne);
      _expectHonestWords(tester);
    });

    testWidgets('says when the disk is under its floor', (tester) async {
      node
        ..underFloor = true
        ..diskFreeBytes = 1 * _gb;
      await show(tester, CommunityBudgetScreen(communities: communities));
      expect(
        find.textContaining('Under 2 GB free: community copies were let go'),
        findsOne,
      );
    });

    testWidgets('lowering says what it does before anything is sent', (
      tester,
    ) async {
      await show(tester, CommunityBudgetScreen(communities: communities));
      await tester.tap(find.text('Budget: 10.0 GB'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), '2');
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.text('Lower the budget to 2 GB?'), findsOne);
      expect(find.text(loweringWords), findsOne);
      expect(node.sent, isEmpty);

      await tester.tap(find.text('Lower it'));
      await tester.pumpAndSettle();
      expect(node.sent, ['budget 2048']);
      // What the node now has.
      expect(find.text('Budget: 2.0 GB'), findsOne);
    });

    testWidgets('raising needs no warning', (tester) async {
      await show(tester, CommunityBudgetScreen(communities: communities));
      await tester.tap(find.text('Budget: 10.0 GB'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), '20');
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Lower the budget'), findsNothing);
      expect(node.sent, ['budget 20480']);
      expect(find.text('Budget: 20.0 GB'), findsOne);
    });

    testWidgets('a budget the node refuses says so, and shows what the node '
        'has', (tester) async {
      await show(tester, CommunityBudgetScreen(communities: communities));
      node.refuse = "the config file can't be written";
      await tester.tap(find.text('Budget: 10.0 GB'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), '20');
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Not changed'), findsOne);
      expect(find.text('Budget: 10.0 GB'), findsOne);
    });

    testWidgets("with the node out of reach the budget can't be changed", (
      tester,
    ) async {
      await communities.refresh();
      node.offline = true;
      await show(tester, CommunityBudgetScreen(communities: communities));
      expect(find.textContaining('This is what it last read'), findsOne);
      expect(find.text('Budget: 10.0 GB'), findsOne);
      await tester.tap(find.text('Budget: 10.0 GB'), warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(find.byType(TextField), findsNothing);
      expect(node.sent, isEmpty);
    });
  });
}
