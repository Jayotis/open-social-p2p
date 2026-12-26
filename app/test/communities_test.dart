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
  DateTime? since,
  List<CommunityCondition> conditions = const [],
  bool member = false,
  CommunityCheck? check,
  List<String> contacts = const [],
  ShortOfNodes? shortOfNodes,
}) => CommunitySubscription(
  id: id,
  name: name,
  state: state,
  sinceMs: since?.millisecondsSinceEpoch ?? _daysAgo(days),
  catchUp: catchUp,
  heldBytes: heldBytes,
  files: files,
  recordsBytes: recordsBytes,
  shareBytes: shareBytes,
  limitMb: limitMb,
  conditions: conditions,
  recognizedMember: member,
  check: check,
  contacts: contacts,
  shortOfNodes: shortOfNodes,
);

/// Gardeners on a node with no node to pull it from.
CommunitySubscription _fromNone({
  int tried = 3,
  CatchUp? catchUp,
  List<String> contacts = const [],
}) => _sub(
  catchUp: catchUp,
  conditions: const [CommunityCondition.noNodeToPullFrom],
  contacts: contacts,
  shortOfNodes: ShortOfNodes(lasted: const Duration(hours: 1), tried: tried),
);

/// Gardeners on a node that pulls it from 1 node, and has for [lasted].
CommunitySubscription _fromOne({
  Duration lasted = const Duration(hours: 2, minutes: 5),
  List<String> contacts = const [],
}) => _sub(
  conditions: const [CommunityCondition.oneNodeToPullFrom],
  contacts: contacts,
  shortOfNodes: ShortOfNodes(lasted: lasted),
);

CommunitySubscription _as(
  CommunitySubscription s, {
  SubscriptionState? state,
  int? limitMb,
  bool noLimit = false,
  List<String>? contacts,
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
  check: (state ?? s.state) == SubscriptionState.checking ? s.check : null,
  contacts: contacts ?? s.contacts,
  shortOfNodes: s.shortOfNodes,
);

/// Kim's node, with fixed answers: it keeps what she changes, as the node
/// does, and can be out of reach, slow to answer, or refusing. A new
/// subscription is checked through its contacts, which do what the test
/// says.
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

  /// Set, the list as it is now is answered only when this completes, or
  /// not at all if it completes with an error.
  Completer<void>? holdList;

  /// It's from before checks were told of: it leaves them out of the list,
  /// and refuses to be asked about one.
  bool older = false;

  /// The checks that ended, as it remembers them.
  final ended = <String, CommunityCheck>{};

  /// The check going on for [id], with what [contacts] did and [left].
  void checks(
    String id, {
    Map<String, (ContactAnswer, int)> did = const {},
    Duration? left,
  }) => _set(id, (s) {
    final was = s.check!;
    return _sub(
      id: id,
      state: SubscriptionState.checking,
      days: 0,
      check: CommunityCheck(
        id: id,
        left: left ?? was.left,
        contacts: [
          for (final c in was.contacts)
            switch (did[c.code]) {
              null => c,
              (final answer, final asks) => CommunityContact(
                c.code,
                answer,
                asks: asks,
              ),
            },
        ],
      ),
    );
  });

  /// The check going on for [id] ends as [how].
  void ends(String id, CheckEnd how) {
    final was = subs.firstWhere((s) => s.id == id).check!;
    ended[id] = CommunityCheck(id: id, contacts: was.contacts, ended: how);
    if (how == CheckEnd.subscribed) {
      _set(id, (s) => _as(s, state: SubscriptionState.active));
    } else {
      subs = [
        for (final s in subs)
          if (s.id != id) s,
      ];
    }
  }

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
    final now = List.of(subs);
    await holdList?.future;
    return now;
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
  Future<CommunityCode> readCode(String text) async {
    final [id, ...rest] = text.split(RegExp(r'\s+'));
    if (rest.any((r) => r.startsWith('?'))) {
      throw Exception("a node in that code isn't a node's code");
    }
    if (id.startsWith('?')) throw Exception("that isn't a community's code");
    final nodes = {
      for (final r in rest)
        if (r != id) r,
    }.toList();
    if (nodes.length > 8) throw Exception('8 nodes at most');
    return CommunityCode(id, nodes);
  }

  /// The check begins at once, and the answer comes when [hold] lets it, as
  /// the node answers once it has asked each contact.
  @override
  Future<CommunitySubscription> subscribe(String code) async {
    if (offline) throw Exception('the node is out of reach');
    sent.add('subscribe $code');
    if (refuse != null) throw Exception(refuse);
    final read = await readCode(code);
    if (subs.any((s) => s.id == read.id)) {
      await hold?.future;
      return subs.firstWhere((s) => s.id == read.id);
    }
    ended.remove(read.id);
    final s = _sub(
      id: read.id,
      name: 'Gardeners',
      state: SubscriptionState.checking,
      days: 0,
      check: older
          ? null
          : CommunityCheck(
              id: read.id,
              left: const Duration(minutes: 10),
              contacts: [
                for (final node in read.nodes)
                  CommunityContact(node, ContactAnswer.notAsked),
              ],
            ),
    );
    subs = [...subs, s];
    await hold?.future;
    if (offline) throw Exception('the connection was lost');
    for (final s in subs) {
      if (s.id == read.id) return s;
    }
    throw Exception('the check was cancelled');
  }

  @override
  Future<CommunityCheck?> check(String id) async {
    if (offline) throw Exception('the node is out of reach');
    if (older) throw Exception('update your node');
    for (final s in subs) {
      if (s.id == id && s.check != null) return s.check;
    }
    return ended[id];
  }

  @override
  Future<CommunityCheck?> cancelCheck(String id) async {
    await _take('cancel $id');
    if (subs.any((s) => s.id == id && s.isNew)) ends(id, CheckEnd.cancelled);
    return check(id);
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
  Future<void> addContact(String id, String code) async {
    await _take('contact $id $code');
    _set(
      id,
      (s) => !s.isNew
          // It keeps 8, and one of those given again is kept once.
          ? _as(
              s,
              contacts: s.contacts.contains(code) || s.contacts.length >= 8
                  ? s.contacts
                  : [...s.contacts, code],
            )
          : _sub(
              id: id,
              state: SubscriptionState.checking,
              days: 0,
              check: CommunityCheck(
                id: id,
                left: s.check!.left,
                contacts: [
                  ...s.check!.contacts,
                  CommunityContact(code, ContactAnswer.notAsked),
                ],
              ),
            ),
    );
  }

  @override
  Future<void> removeContact(String id, String code) async {
    await _take('remove $id $code');
    _set(
      id,
      (s) => _as(
        s,
        contacts: [
          for (final c in s.contacts)
            if (c != code) c,
        ],
      ),
    );
  }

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
  late DateTime clock;
  late Communities communities;

  setUp(() {
    node = FakeNode();
    online = true;
    clock = _now;
    communities = Communities(node, online: () => online, now: () => clock);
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

  /// A phone's own size, with [text] as large as she set it.
  Future<void> showOnPhone(
    WidgetTester tester,
    Widget screen, {
    double text = 1,
  }) async {
    tester.view.physicalSize = const Size(1080, 2160);
    tester.view.devicePixelRatio = 3.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(
            context,
          ).copyWith(textScaler: TextScaler.linear(text)),
          child: child!,
        ),
        home: screen,
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  /// Whether she sees the middle of [what] without scrolling, with nothing
  /// over it.
  bool inView(Finder what) => what.hitTestable().evaluate().length == 1;

  /// The app reaches the node, or loses it, as the rest of the app sees it.
  Future<void> reaches(WidgetTester tester, bool now) async {
    online = now;
    node.offline = !now;
    communities.reachabilityChanged();
    await tester.pump();
    await tester.pump();
  }

  /// Lets a dialog or a page come or go. A screen with something under way
  /// on it never settles by itself.
  Future<void> turn(WidgetTester tester) async {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump();
  }

  /// The next time the screen reads the node by itself.
  Future<void> nextRead(WidgetTester tester) async {
    await tester.pump(const Duration(seconds: 3));
    await tester.pump();
    await tester.pump();
  }

  SubscribeSheet sheet([List<String> nodes = const []]) => SubscribeSheet(
    communities: communities,
    code: CommunityCode('gardeners', nodes),
  );

  Future<void> tap(WidgetTester tester, String text) async {
    await tester.tap(find.text(text).last);
    await turn(tester);
  }

  /// Whether the button named [text] can be tapped.
  bool canTap(WidgetTester tester, String text) => tester
      .widget<ButtonStyleButton>(
        find.ancestor(
          of: find.text(text),
          matching: find.byWidgetPredicate((w) => w is ButtonStyleButton),
        ),
      )
      .enabled;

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
      await show(tester, sheet());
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

    testWidgets('shows Checking, then that it is subscribed, only as the '
        'node says so', (tester) async {
      node.hold = Completer<void>();
      await show(tester, sheet());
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
      await show(tester, sheet());
      await tester.tap(find.text('Subscribe'));
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('Checking'), findsOne);
      // No node sent it within the check's time: it dropped the
      // subscription.
      node.ends('gardeners', CheckEnd.timedOut);
      await nextRead(tester);
      expect(
        find.textContaining('10 minutes passed, and no node sent this'),
        findsOne,
      );
      expect(find.textContaining('Nothing was kept on your node'), findsOne);
      expect(find.textContaining('Subscribed.'), findsNothing);
    });

    testWidgets('with a node from before checks were told of, it says what '
        'it did then', (tester) async {
      node.older = true;
      await show(tester, sheet(['kims']));
      await tap(tester, 'Subscribe');
      expect(find.textContaining('Checking: your node is reading'), findsOne);
      // It has no request that cancels a check alone, so none is offered.
      expect(find.text('Cancel'), findsNothing);
      node.subs = [];
      await tester.pump(const Duration(seconds: 3));
      await turn(tester);
      expect(
        find.textContaining("your node couldn't check this community"),
        findsOne,
      );
      expect(find.textContaining('Nothing was kept on your node'), findsOne);
    });

    testWidgets('says why when the node refuses', (tester) async {
      node.refuse = 'that code is for no community';
      await show(tester, sheet());
      await tester.tap(find.text('Subscribe'));
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('Not subscribed:'), findsOne);
      expect(find.textContaining('that code is for no community'), findsOne);
      expect(node.subs, isEmpty);
    });

    testWidgets('lists the nodes the code names, and asks those she adds '
        'after them', (tester) async {
      await show(tester, sheet(['alices', 'bobs', 'kims']));
      for (final node in ['alices', 'bobs', 'kims']) {
        expect(find.text('Node $node'), findsOne);
      }
      // After all the sheet says, and before the button.
      final field = tester.getCenter(find.byType(TextField)).dy;
      expect(
        tester.getBottomLeft(find.text(lines.last)).dy,
        lessThan(tester.getTopLeft(find.text('Node alices')).dy),
      );
      expect(field, lessThan(tester.getTopLeft(find.text('Subscribe')).dy));

      Future<void> add(String code) async {
        await tester.enterText(find.byType(TextField), code);
        await tester.tap(find.byTooltip('Add this node'));
        await turn(tester);
      }

      // One that isn't a node's code is refused where she typed it.
      await add('?nonsense');
      expect(find.text("That isn't a node's code."), findsOne);
      // One named twice counts once.
      await add('bobs');
      expect(find.text('Node bobs'), findsOne);
      await add('erins');
      // A code still in the field is asked too: it isn't passed over.
      await tester.enterText(find.byType(TextField), 'franks');
      await tap(tester, 'Subscribe');
      expect(node.sent, ['subscribe gardeners alices bobs kims erins franks']);
    });

    testWidgets('takes 8 nodes at most, and one she takes off makes room', (
      tester,
    ) async {
      final eight = [for (var n = 1; n <= 8; n++) 'node$n'];
      await show(tester, sheet(eight));
      expect(find.byType(TextField), findsNothing);
      expect(find.textContaining('the most one check asks'), findsOne);
      await tester.tap(find.byTooltip("Don't ask Node node3"));
      await tester.pump();
      expect(find.text('Node node3'), findsNothing);
      // Two at once would be nine.
      await tester.enterText(find.byType(TextField), 'node9 node10');
      await tap(tester, 'Subscribe');
      expect(find.text('One check asks 8 nodes at most.'), findsOne);
      expect(node.sent, isEmpty);
      await tester.enterText(find.byType(TextField), 'node9');
      await tap(tester, 'Subscribe');
      expect(node.sent, [
        'subscribe gardeners node1 node2 node4 node5 node6 node7 node8 node9',
      ]);
    });

    testWidgets('while it checks, shows what each node did and the time '
        'left, before the request is answered', (tester) async {
      node.hold = Completer<void>();
      await show(tester, sheet(['alices', 'kims']));
      await tap(tester, 'Subscribe');
      expect(find.text('Asking your node…'), findsOne);
      await nextRead(tester);
      expect(find.text('About 10 minutes left.'), findsOne);
      expect(find.text('Not asked yet'), findsNWidgets(2));

      node.checks(
        'gardeners',
        did: {'alices': (ContactAnswer.noAnswer, 1)},
        left: const Duration(minutes: 9, seconds: 50),
      );
      await nextRead(tester);
      expect(find.text('No answer (asked once)'), findsOne);
      expect(find.text('Not asked yet'), findsOne);
      expect(find.textContaining('a few minutes later'), findsOne);
      _expectHonestWords(tester);

      // The second sends it, and the request is answered.
      node.ends('gardeners', CheckEnd.subscribed);
      node.hold!.complete();
      await turn(tester);
      expect(find.text('Subscribed. Your node has started.'), findsOne);
    });

    testWidgets('when the only node says no at once, she adds another and is '
        'subscribed through it', (tester) async {
      await show(tester, sheet(['alices']));
      await tap(tester, 'Subscribe');
      node.checks(
        'gardeners',
        did: {'alices': (ContactAnswer.notServing, 1)},
        left: const Duration(minutes: 9, seconds: 58),
      );
      await nextRead(tester);
      expect(
        find.text("It answered, and isn't serving this community"),
        findsOne,
      );
      expect(find.textContaining('nobody else to ask'), findsOne);
      expect(find.text('About 10 minutes left.'), findsOne);

      await tap(tester, 'Add a contact');
      await tester.enterText(find.byType(TextField), 'alices');
      await tester.pump();
      await tap(tester, 'Add');
      expect(find.text('Your node has that one already.'), findsOne);
      await tester.enterText(find.byType(TextField), 'kims');
      await tester.pump();
      await tap(tester, 'Add');
      expect(node.sent, [
        'subscribe gardeners alices',
        'contact gardeners kims',
      ]);
      expect(find.text('Node kims'), findsOne);
      expect(find.textContaining('nobody else to ask'), findsNothing);

      node.ends('gardeners', CheckEnd.subscribed);
      await nextRead(tester);
      expect(find.text('Subscribed. Your node has started.'), findsOne);
    });

    testWidgets('cancelling ends the check, while the request still waits', (
      tester,
    ) async {
      node.hold = Completer<void>();
      final request = node.hold!;
      await show(tester, sheet(['alices']));
      await tap(tester, 'Subscribe');
      await nextRead(tester);
      node.hold = null;
      await tap(tester, 'Cancel');
      expect(node.sent, ['subscribe gardeners alices', 'cancel gardeners']);
      // The request it cancelled fails, and that isn't told as a refusal.
      request.complete();
      await turn(tester);
      expect(find.text(endWords(CheckEnd.cancelled)), findsOne);
      expect(find.textContaining('Not subscribed:'), findsNothing);
      expect(node.subs, isEmpty);
    });

    testWidgets('cancelling a moment after a node sent it leaves her '
        'subscribed, and says so', (tester) async {
      await show(tester, sheet(['kims']));
      await tap(tester, 'Subscribe');
      // The node is subscribed, and her phone hasn't read it yet.
      node.ends('gardeners', CheckEnd.subscribed);
      expect(find.text('Cancel'), findsOne);
      await tap(tester, 'Cancel');
      expect(find.text(cancelledTooLateWords), findsOne);
      expect(find.text('Subscribed. Your node has started.'), findsOne);
      // Nothing ended the subscription: leaving is hers to confirm.
      expect(node.sent, ['subscribe gardeners kims', 'cancel gardeners']);
      expect(node.subs.single.state, SubscriptionState.active);
    });

    testWidgets("a cancel that isn't answered isn't told as done, nor as not "
        'done', (tester) async {
      await show(tester, sheet(['kims']));
      await tap(tester, 'Subscribe');
      node.offline = true;
      await tap(tester, 'Cancel');
      expect(find.textContaining('may not have heard'), findsOne);
      expect(find.textContaining('Not cancelled'), findsNothing);
      // Until it answers she can't cancel or add, and is told why.
      expect(find.textContaining('goes on checking on its own'), findsOne);
      expect(canTap(tester, 'Cancel'), isFalse);
      expect(canTap(tester, 'Add a contact'), isFalse);
      node.offline = false;
      await nextRead(tester);
      expect(canTap(tester, 'Cancel'), isTrue);
      // One it refuses is told so, with the check as it was.
      node.refuse = 'the node is shutting down';
      await tap(tester, 'Cancel');
      expect(find.textContaining('Checking: your node'), findsOne);
      expect(node.subs, hasLength(1));
    });

    testWidgets('when it ends she reads what each node did, and can '
        'subscribe again with them and others', (tester) async {
      await show(tester, sheet(['alices', 'bobs']));
      await tap(tester, 'Subscribe');
      await tap(tester, 'Add a contact');
      await tester.enterText(find.byType(TextField), 'erins');
      await tester.pump();
      await tap(tester, 'Add');
      node.checks(
        'gardeners',
        did: {
          'alices': (ContactAnswer.noAnswer, 4),
          'bobs': (ContactAnswer.badRecord, 1),
          'erins': (ContactAnswer.busy, 2),
        },
      );
      node.ends('gardeners', CheckEnd.timedOut);
      await nextRead(tester);
      expect(find.text(endWords(CheckEnd.timedOut)), findsOne);
      expect(find.text('No answer (asked 4 times)'), findsOne);
      expect(
        find.text('It sent a founding record that failed its checks'),
        findsOne,
      );
      expect(find.text('Busy (asked twice)'), findsOne);
      expect(find.text('Cancel'), findsNothing);
      _expectHonestWords(tester);

      await tap(tester, 'Subscribe again');
      // Back before the button, with all the sheet says above it.
      for (final line in lines) {
        expect(find.text(line), findsOne, reason: line);
      }
      node.sent.clear();
      await tester.enterText(find.byType(TextField), 'kims');
      await tap(tester, 'Subscribe');
      expect(node.sent, ['subscribe gardeners alices bobs erins kims']);
      expect(find.textContaining('Checking: your node is reading'), findsOne);
    });

    testWidgets('says when there was no room for it, and when its node no '
        'longer knows', (tester) async {
      await show(tester, sheet(['kims']));
      await tap(tester, 'Subscribe');
      node.ends('gardeners', CheckEnd.noRoom);
      await nextRead(tester);
      expect(find.text(endWords(CheckEnd.noRoom)), findsOne);

      await tap(tester, 'Subscribe again');
      await tap(tester, 'Subscribe');
      node.checks('gardeners', did: {'kims': (ContactAnswer.noAnswer, 1)});
      await nextRead(tester);
      // Started again meanwhile, it remembers nothing of the check.
      node.subs = [];
      await nextRead(tester);
      expect(find.text(endWords(CheckEnd.unknown)), findsOne);
      expect(find.text('No answer (asked once)'), findsOne);
    });

    testWidgets('one she had, paused for room, is checked again and has no '
        '10 minutes', (tester) async {
      node.subs = [_sub(state: SubscriptionState.paused)];
      await show(tester, sheet());
      node.hold = Completer<void>();
      final request = node.hold!;
      await tap(tester, 'Subscribe');
      await nextRead(tester);
      // Paused still, so nothing says that the node has started.
      expect(find.text('Asking your node…'), findsOne);
      node.subs = [
        _sub(
          state: SubscriptionState.checking,
          check: const CommunityCheck(id: 'gardeners', afterPause: true),
        ),
      ];
      request.complete();
      await turn(tester);
      expect(find.text(checkingAgainWords(node.subs.single)), findsOne);
      expect(find.textContaining('10 minutes'), findsNothing);
      expect(find.text('Cancel'), findsNothing);
      node.subs = [_sub()];
      await nextRead(tester);
      expect(find.text('Subscribed. Your node has started.'), findsOne);
    });

    testWidgets('one she had, with nobody left to ask, says so and takes '
        'another node', (tester) async {
      node.subs = [_sub(state: SubscriptionState.paused)];
      await show(tester, sheet(['kims']));
      node.hold = Completer<void>();
      await tap(tester, 'Subscribe');
      final alone = _sub(
        state: SubscriptionState.checking,
        catchUp: CatchUp.unavailable,
        conditions: const [CommunityCondition.noNodeToAsk],
        check: const CommunityCheck(
          id: 'gardeners',
          afterPause: true,
          asked: 1,
        ),
      );
      node.subs = [alone];
      node.hold!.complete();
      await turn(tester);
      expect(
        find.text(conditionWords(CommunityCondition.noNodeToAsk, alone)),
        findsOne,
      );
      expect(find.textContaining('is asking the nodes it knows'), findsNothing);
      await tap(tester, 'Ask another node');
      expect(find.text('Node kims'), findsOne);
      await tester.enterText(find.byType(TextField), 'alices');
      await tap(tester, 'Subscribe');
      expect(node.sent, [
        'subscribe gardeners kims',
        'subscribe gardeners kims alices',
      ]);
    });

    testWidgets('an answer lost on its way is settled by what the node has', (
      tester,
    ) async {
      // The node began, and the phone lost it before it answered.
      node.hold = Completer<void>();
      await show(tester, sheet(['kims']));
      await tap(tester, 'Subscribe');
      node.offline = true;
      node.hold!.complete();
      await turn(tester);
      expect(find.textContaining('It may have begun'), findsOne);
      expect(find.textContaining('Not subscribed'), findsNothing);
      node.offline = false;
      await nextRead(tester);
      expect(find.textContaining('Checking: your node is reading'), findsOne);
      expect(find.text('Node kims'), findsOne);
    });

    testWidgets('a request that never came to the node is told as refused '
        'once it says so', (tester) async {
      node.hold = Completer<void>();
      await show(tester, sheet(['kims']));
      await tap(tester, 'Subscribe');
      node.subs = [];
      node.offline = true;
      node.hold!.complete();
      await turn(tester);
      expect(find.textContaining('It may have begun'), findsOne);
      node.offline = false;
      await nextRead(tester);
      expect(find.textContaining('Not subscribed:'), findsOne);
      // Her nodes are still in the list, and she can try again.
      expect(find.text('Node kims'), findsOne);
      expect(canTap(tester, 'Subscribe'), isTrue);
    });

    for (final text in [1.0, 1.6]) {
      testWidgets('on a phone, the check comes into view with its controls, '
          'and stays so with 8 nodes (text $text)', (tester) async {
        final seven = [for (var n = 1; n <= 7; n++) 'node$n'];
        await showOnPhone(tester, sheet(seven), text: text);
        // The button is after everything the sheet says.
        expect(inView(find.text('Subscribe')), isFalse);
        await tester.ensureVisible(find.text('Subscribe'));
        await tester.pump();
        await tap(tester, 'Subscribe');
        expect(inView(find.textContaining('Checking: your node')), isTrue);
        expect(inView(find.text('About 10 minutes left.')), isTrue);
        expect(inView(find.text('Node node1')), isTrue);
        expect(inView(find.text('Add a contact')), isTrue);
        expect(inView(find.text('Cancel')), isTrue);

        await tap(tester, 'Add a contact');
        await tester.enterText(find.byType(TextField), 'node8');
        await tester.pump();
        await tap(tester, 'Add');
        // Eight is all one check asks. She can read them all, and cancel
        // from wherever she is.
        await tester.dragUntilVisible(
          find.textContaining('One check asks 8 nodes'),
          find.byType(ListView),
          const Offset(0, -100),
        );
        await turn(tester);
        expect(find.text('Add a contact'), findsNothing);
        expect(inView(find.text('Cancel')), isTrue);

        // The last sends it. What came of it is in view too.
        node.checks(
          'gardeners',
          did: {
            for (final n in seven) n: (ContactAnswer.noAnswer, 1),
            'node8': (ContactAnswer.served, 1),
          },
        );
        node.ends('gardeners', CheckEnd.subscribed);
        await nextRead(tester);
        expect(inView(find.text('Subscribed. Your node has started.')), isTrue);
        expect(inView(find.text('Subscribed through Node node8')), isTrue);
        expect(inView(find.text('Done')), isTrue);
        expect(tester.takeException(), isNull);
      });
    }

    testWidgets('on a phone, a refusal is in view at the button she tapped', (
      tester,
    ) async {
      node.refuse = 'that code is for no community';
      node.hold = Completer<void>();
      await showOnPhone(tester, sheet(['kims']));
      await tester.ensureVisible(find.text('Subscribe'));
      await tester.pump();
      await tap(tester, 'Subscribe');
      expect(inView(find.textContaining('Not subscribed:')), isTrue);
      expect(inView(find.text('Subscribe')), isTrue);
    });

    testWidgets('once subscribed, says which node sent it and what each '
        'other did, even if it was over before the first read', (tester) async {
      node.hold = Completer<void>();
      await show(tester, sheet(['alices', 'bobs', 'kims', 'erins']));
      await tap(tester, 'Subscribe');
      node.checks(
        'gardeners',
        did: {
          'alices': (ContactAnswer.noAnswer, 1),
          'bobs': (ContactAnswer.notServing, 1),
          'kims': (ContactAnswer.served, 1),
        },
      );
      node.ends('gardeners', CheckEnd.subscribed);
      node.hold!.complete();
      await turn(tester);
      expect(find.text('Subscribed. Your node has started.'), findsOne);
      expect(find.text('Subscribed through Node kims'), findsOne);
      expect(find.text('No answer (asked once)'), findsOne);
      expect(
        find.text("It answered, and isn't serving this community"),
        findsOne,
      );
      expect(find.text('It sent the founding record'), findsOne);
      // It's over, so "yet" would be wrong.
      expect(find.text('Not asked'), findsOne);
      _expectHonestWords(tester);

      // Her subscription's page says the same, as long as the node knows.
      Widget page() => SubscriptionScreen(
        key: UniqueKey(),
        communities: communities,
        id: 'gardeners',
      );
      await show(tester, page());
      expect(find.text('Subscribed through Node kims'), findsOne);
      expect(find.text('Pause'), findsOne);
      clock = clock.add(const Duration(minutes: 11));
      await show(tester, page());
      expect(find.textContaining('Subscribed through'), findsNothing);
      expect(find.text('Active'), findsOne);
    });

    testWidgets('a node that tells of no checks subscribes her all the same', (
      tester,
    ) async {
      node.older = true;
      await show(tester, sheet(['kims']));
      node.hold = Completer<void>();
      await tap(tester, 'Subscribe');
      node._set('gardeners', (s) => _as(s, state: SubscriptionState.active));
      node.hold!.complete();
      await turn(tester);
      expect(find.text('Subscribed. Your node has started.'), findsOne);
      expect(find.textContaining('Subscribed through'), findsNothing);
      expect(communities.stale, isFalse);
    });

    testWidgets('says so as soon as the app loses the node, and Subscribe '
        'waits', (tester) async {
      await show(tester, sheet(['kims']));
      expect(canTap(tester, 'Subscribe'), isTrue);
      await reaches(tester, false);
      expect(canTap(tester, 'Subscribe'), isFalse);
      expect(find.textContaining('it waits until your phone'), findsOne);
      await reaches(tester, true);
      expect(canTap(tester, 'Subscribe'), isTrue);
      expect(node.sent, isEmpty);

      await tap(tester, 'Subscribe');
      await reaches(tester, false);
      expect(find.textContaining('goes on checking on its own'), findsOne);
      expect(canTap(tester, 'Cancel'), isFalse);
      expect(canTap(tester, 'Add a contact'), isFalse);
      await reaches(tester, true);
      expect(canTap(tester, 'Cancel'), isTrue);
    });

    testWidgets("can't be tapped while the node is out of reach, and says "
        'why', (tester) async {
      node.offline = true;
      await show(tester, sheet());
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

    test('since when is told by the date, not by 24 hours', () {
      String words(DateTime since, DateTime now) =>
          sinceWords(_sub(since: since), now);
      final evening = DateTime(2026, 12, 25, 23, 50);
      // Minutes or hours later, and the day after all the same.
      expect(
        words(evening, DateTime(2026, 12, 26, 0, 10)),
        'Subscribed yesterday',
      );
      expect(
        words(DateTime(2026, 12, 25, 9, 43), DateTime(2026, 12, 26, 9, 36)),
        'Subscribed yesterday',
      );
      expect(
        words(evening, DateTime(2026, 12, 25, 23, 59)),
        'Subscribed today',
      );
      // 47 hours, and two dates on.
      expect(
        words(DateTime(2026, 12, 24, 23), DateTime(2026, 12, 26, 22)),
        'Subscribed 2 days ago',
      );
      // Through a day of 23 hours, where clocks go forward.
      expect(
        words(DateTime(2026, 3, 7, 12), DateTime(2026, 3, 9, 1)),
        'Subscribed 2 days ago',
      );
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
        CommunityCondition.noNodeToAsk:
            'Not receiving this community. Your node has no node to pull it '
            'from.',
        CommunityCondition.noNodeToPullFrom:
            'Not receiving this community. Your node has no node to pull it '
            "from. The 5 it tried didn't answer, or aren't serving it.",
        CommunityCondition.oneNodeToPullFrom:
            'Receiving this community from 1 node only. Your node has found '
            'no other for 2 hours.',
      };
      node.subs = [
        _sub(
          state: SubscriptionState.paused,
          conditions: CommunityCondition.values,
          shortOfNodes: const ShortOfNodes(
            lasted: Duration(hours: 2, minutes: 59),
            tried: 5,
          ),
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
        expect(conditionWords(c, _sub()), isNotEmpty);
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

    /// Gardeners, being checked through Alice's and Kim's nodes.
    CommunitySubscription checking({
      ContactAnswer alices = ContactAnswer.noAnswer,
    }) => _sub(
      state: SubscriptionState.checking,
      days: 0,
      check: CommunityCheck(
        id: 'gardeners',
        left: const Duration(minutes: 7, seconds: 10),
        contacts: [
          CommunityContact('alices', alices, asks: 1),
          const CommunityContact('kims', ContactAnswer.notAsked),
        ],
        asked: 1,
      ),
    );

    testWidgets('a new one being checked shows its check, and is cancelled, '
        'not unsubscribed from', (tester) async {
      node.subs = [checking()];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.text('Checking · About 7 minutes left'), findsOne);
      await tester.tap(find.text('Gardeners'));
      await turn(tester);
      expect(find.text('Node alices'), findsOne);
      expect(find.text('No answer (asked once)'), findsOne);
      expect(find.text('Not asked yet'), findsOne);
      expect(find.text('About 7 minutes left.'), findsOne);
      // There's nothing to leave, pause or limit yet, and the nodes asked
      // aren't taken off one by one: the node refuses that.
      for (final word in ['Unsubscribe', 'Pause', 'Resume', 'Advanced']) {
        expect(find.text(word), findsNothing, reason: word);
      }
      expect(find.byIcon(Icons.close), findsNothing);
      _expectHonestWords(tester);

      // The time left is the node's, counted down by the phone's own clock,
      // whatever the node's says.
      clock = clock.add(const Duration(minutes: 6, seconds: 20));
      node.offline = true;
      await nextRead(tester);
      expect(find.text('Less than a minute left.'), findsOne);
      expect(find.textContaining('goes on checking on its own'), findsOne);
      node.offline = false;
      await nextRead(tester);

      await tap(tester, 'Cancel');
      expect(node.sent, ['cancel gardeners']);
      expect(find.text(endWords(CheckEnd.cancelled)), findsOne);
    });

    testWidgets('one cancelled too late stays subscribed, and leaving it '
        'still asks her first', (tester) async {
      node.subs = [checking()];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      // Kim's node sent it just now, and it made her a member again.
      node.ends('gardeners', CheckEnd.subscribed);
      node.subs = [_sub(member: true)];
      await tap(tester, 'Cancel');
      expect(node.sent, ['cancel gardeners']);
      expect(find.text(cancelledTooLateWords), findsOne);
      expect(find.text('Active'), findsOne);
      expect(node.subs, hasLength(1));

      await tap(tester, 'Unsubscribe');
      expect(find.text('Unsubscribe from Gardeners?'), findsOne);
      expect(find.text(unsubscribeWords), findsOne);
      expect(find.text(leavingIsPublicWords), findsOne);
      expect(node.sent, [
        'cancel gardeners',
      ], reason: 'nothing before she says');
      await tester.tap(find.widgetWithText(TextButton, 'Unsubscribe'));
      await turn(tester);
      expect(node.sent, ['cancel gardeners', 'unsubscribe gardeners']);
    });

    testWidgets('a check that ends while she looks says how, and opens the '
        'sheet again with the same nodes', (tester) async {
      node.subs = [checking(alices: ContactAnswer.notServing)];
      await communities.refresh();
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      node.ends('gardeners', CheckEnd.timedOut);
      await nextRead(tester);
      expect(find.text(endWords(CheckEnd.timedOut)), findsOne);
      expect(
        find.text("It answered, and isn't serving this community"),
        findsOne,
      );
      await tap(tester, 'Subscribe again');
      expect(find.byType(SubscribeSheet), findsOne);
      expect(find.text(subscribeSeen), findsOne);
      expect(find.text('Node alices'), findsOne);
      expect(find.text('Node kims'), findsOne);
      expect(node.sent, isEmpty);
    });

    testWidgets('one checked again after a pause for room is left, not '
        'cancelled', (tester) async {
      node.subs = [
        _sub(
          state: SubscriptionState.checking,
          catchUp: CatchUp.unavailable,
          check: const CommunityCheck(
            id: 'gardeners',
            afterPause: true,
            asked: 3,
          ),
        ),
      ];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(
        find.textContaining(
          'Checking · Nobody answered just now; still trying',
        ),
        findsOne,
      );
      await tester.tap(find.text('Gardeners'));
      await tester.pumpAndSettle();
      expect(find.text(checkingAgainWords(node.subs.single)), findsOne);
      expect(find.text('Cancel'), findsNothing);
      expect(find.text('Add a contact'), findsOne);
      // It has no end to wait for, so it's read no more often than others.
      final lists = node.lists;
      for (var i = 0; i < 60; i++) {
        await tester.pump(const Duration(seconds: 1));
      }
      expect(node.lists - lists, 6);
      await tap(tester, 'Unsubscribe');
      expect(find.text('Unsubscribe from Gardeners?'), findsOne);
      await tester.tap(find.widgetWithText(TextButton, 'Unsubscribe'));
      await tester.pumpAndSettle();
      expect(node.sent, ['unsubscribe gardeners']);
    });

    testWidgets('with nobody left to ask, it says so with how many it tried, '
        'and offers a contact right there', (tester) async {
      CommunitySubscription tried(int asked) => _sub(
        state: SubscriptionState.checking,
        catchUp: CatchUp.unavailable,
        conditions: const [CommunityCondition.noNodeToAsk],
        check: CommunityCheck(id: 'gardeners', afterPause: true, asked: asked),
      );
      const start =
          'Not receiving this community. Your node has no node to pull it '
          'from.';
      String words(int asked) =>
          conditionWords(CommunityCondition.noNodeToAsk, tried(asked));
      expect(
        words(3),
        "$start The 3 it tried didn't answer, or aren't serving it.",
      );
      expect(
        words(1),
        "$start The 1 it tried didn't answer, or isn't serving it.",
      );
      // Started again since, it counts none.
      expect(words(0), start);

      node.subs = [tried(3)];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.textContaining(words(3)), findsOne);
      expect(find.textContaining('still trying'), findsNothing);
      await tester.tap(find.text('Gardeners'));
      await tester.pumpAndSettle();
      expect(find.text(words(3)), findsOne);
      expect(find.textContaining('still trying'), findsNothing);
      expect(find.textContaining('is asking the nodes it knows'), findsNothing);
      // Above everything else she can do.
      expect(
        tester.getTopLeft(find.text('Add a contact')).dy,
        lessThan(tester.getTopLeft(find.text('Unsubscribe')).dy),
      );
      _expectHonestWords(tester);
      await tap(tester, 'Add a contact');
      await tester.enterText(find.byType(TextField), 'kims');
      await tester.pump();
      await tap(tester, 'Add');
      expect(node.sent, ['contact gardeners kims']);
    });

    test('the words for no node to pull from, and for one', () {
      String none(int tried) => conditionWords(
        CommunityCondition.noNodeToPullFrom,
        _fromNone(tried: tried),
      );
      const start =
          'Not receiving this community. Your node has no node to pull it '
          'from.';
      expect(none(0), start);
      expect(
        none(1),
        "$start The 1 it tried didn't answer, or isn't serving it.",
      );
      expect(
        none(7),
        "$start The 7 it tried didn't answer, or aren't serving it.",
      );
      String one(Duration lasted) => conditionWords(
        CommunityCondition.oneNodeToPullFrom,
        _fromOne(lasted: lasted),
      );
      const from1 = 'Receiving this community from 1 node only.';
      const found = 'Your node has found no other for';
      expect(one(const Duration(hours: 2)), '$from1 $found 2 hours.');
      expect(one(const Duration(hours: 47)), '$from1 $found 47 hours.');
      expect(one(const Duration(hours: 50)), '$from1 $found 2 days.');
      expect(one(const Duration(days: 40)), '$from1 $found 40 days.');
      // Of these only the first is a fault. The other is for her to know.
      expect(CommunityCondition.noNodeToPullFrom.notReceiving, isTrue);
      expect(CommunityCondition.oneNodeToPullFrom.notReceiving, isFalse);
      expect(
        conditionRemedy(CommunityCondition.oneNodeToPullFrom),
        startsWith('Nothing you need to do'),
      );
    });

    /// Whether [text] comes under a sign that something is wrong, and not
    /// one that it's only for her to know.
    bool warns(WidgetTester tester, String text) {
      final row = find.ancestor(
        of: find.text(text),
        matching: find.byType(ListTile),
      );
      bool has(IconData icon) => find
          .descendant(of: row, matching: find.byIcon(icon))
          .evaluate()
          .isNotEmpty;
      expect(has(Icons.warning_amber), isNot(has(Icons.info_outline)));
      return has(Icons.warning_amber);
    }

    double top(WidgetTester tester, String text) =>
        tester.getTopLeft(find.text(text)).dy;

    testWidgets('with no node to pull it from, it warns that nothing arrives, '
        'and offers a contact right there', (tester) async {
      final sub = _fromNone(
        catchUp: CatchUp.synchronizing,
        contacts: const ['alices'],
      );
      final words = conditionWords(CommunityCondition.noNodeToPullFrom, sub);
      node.subs = [sub];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.textContaining(words), findsOne);
      // It doesn't say that it's catching up as well.
      expect(find.textContaining('Catching up'), findsNothing);
      await tap(tester, 'Gardeners');
      expect(find.text('Active'), findsOne);
      expect(warns(tester, words), isTrue);
      expect(find.text('Catching up'), findsNothing);
      // The way to help, then the contact that didn't, over all else.
      expect(top(tester, words), lessThan(top(tester, 'Add a contact')));
      expect(
        top(tester, 'Add a contact'),
        lessThan(top(tester, 'Node alices')),
      );
      expect(top(tester, 'Node alices'), lessThan(top(tester, 'Pause')));
      _expectHonestWords(tester);
      await tap(tester, 'Add a contact');
      expect(find.textContaining('Your node tries it soon'), findsOne);
      await tester.enterText(find.byType(TextField), 'kims');
      await tester.pump();
      await tap(tester, 'Add');
      expect(node.sent, ['contact gardeners kims']);
      expect(find.text('Node kims'), findsOne);
    });

    testWidgets('with one node to pull it from, it tells her so and asks '
        'nothing of her', (tester) async {
      final sub = _fromOne();
      final words = conditionWords(CommunityCondition.oneNodeToPullFrom, sub);
      node.subs = [sub];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(find.textContaining(words), findsOne);
      await tap(tester, 'Gardeners');
      expect(warns(tester, words), isFalse);
      expect(find.byIcon(Icons.warning_amber), findsNothing);
      expect(find.textContaining('Nothing you need to do'), findsOne);
      // Adding one is there to be found, after what she'd come for.
      expect(
        top(tester, 'Unsubscribe'),
        lessThan(top(tester, 'Add a contact')),
      );
      _expectHonestWords(tester);
    });

    testWidgets('either notice goes from an open screen by itself, once the '
        'node has 2 to pull from', (tester) async {
      Future<void> read() async {
        await tester.pump(const Duration(seconds: 10));
        await tester.pump();
      }

      Finder notice() => find.textContaining('eceiving this community');
      // What a node with 2 or 3 says: nothing, while it goes on looking.
      final enough = _sub(contacts: const ['alices', 'kims']);
      node.subs = [
        _fromOne(contacts: const ['alices', 'kims']),
      ];
      await show(tester, SubscriptionsScreen(communities: communities));
      expect(notice(), findsOne);
      node.subs = [enough];
      await read();
      expect(notice(), findsNothing);

      // It comes back when they're one again, or none, and goes the same
      // way from the community's page.
      await tap(tester, 'Gardeners');
      for (final short in [
        _fromOne(contacts: const ['alices', 'kims']),
        _fromNone(contacts: const ['alices', 'kims']),
      ]) {
        node.subs = [short];
        await read();
        expect(notice(), findsOne);
        expect(find.text('Node alices'), findsOne);
        node.subs = [enough];
        await read();
        expect(notice(), findsNothing);
        expect(find.byIcon(Icons.warning_amber), findsNothing);
        // Her contacts are back under Advanced.
        expect(find.text('Add a contact'), findsNothing);
      }
      expect(node.sent, isEmpty);
    });

    testWidgets('lists the contacts she gave, and removes one only once she '
        'has read what that does', (tester) async {
      const alices = 'a11ce5a11ce5a11ce5a11ce5';
      node.subs = [
        _sub(contacts: const [alices, 'bobs']),
      ];
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      expect(find.text('Node a11ce5a11c'), findsNothing);
      await tap(tester, 'Advanced');
      // In the order she gave them.
      expect(
        top(tester, 'Node a11ce5a11c'),
        lessThan(top(tester, 'Node bobs')),
      );
      expect(find.text('A contact you gave'), findsNWidgets(2));
      _expectHonestWords(tester);

      await tester.tap(find.byTooltip('Remove Node a11ce5a11c'));
      await turn(tester);
      expect(find.text('Remove Node a11ce5a11c?'), findsOne);
      expect(find.text(removeContactWords), findsOne);
      // The whole code, which nothing else shows her.
      expect(find.text(alices), findsOne);
      _expectHonestWords(tester);
      await tap(tester, 'Cancel');
      expect(node.sent, isEmpty);

      await tester.tap(find.byTooltip('Remove Node a11ce5a11c'));
      await turn(tester);
      node.hold = Completer<void>();
      await tap(tester, 'Remove');
      // Not before the node says so.
      expect(node.sent, ['remove gardeners $alices']);
      expect(find.text('Waiting for your node…'), findsOne);
      expect(find.text('Node a11ce5a11c'), findsOne);
      node.hold!.complete();
      node.hold = null;
      await turn(tester);
      expect(find.text('Node a11ce5a11c'), findsNothing);
      expect(find.text('Node bobs'), findsOne);

      // One the node refuses to take off stays, with why.
      node.refuse = "that node isn't one of this community's contacts";
      await tester.tap(find.byTooltip('Remove Node bobs'));
      await turn(tester);
      await tap(tester, 'Remove');
      expect(find.textContaining('Not changed: '), findsOne);
      expect(find.text('Node bobs'), findsOne);

      // Nothing is sent, or kept to send, without the node.
      node.refuse = null;
      node.sent.clear();
      await reaches(tester, false);
      await tester.tap(find.byTooltip('Remove Node bobs'), warnIfMissed: false);
      await turn(tester);
      expect(find.byType(AlertDialog), findsNothing);
      expect(node.sent, isEmpty);
    });

    testWidgets('a contact given again is tried again, and a ninth is said '
        'not to be kept', (tester) async {
      final eight = [for (var n = 1; n <= 8; n++) 'node$n'];
      node.subs = [_sub(contacts: eight.sublist(0, 7))];
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      await tap(tester, 'Advanced');
      Future<void> give(String code) async {
        await tap(tester, 'Add a contact');
        await tester.enterText(find.byType(TextField), code);
        await tester.pump();
        await tap(tester, 'Add');
      }

      // Its machine was off for a week, say, and is back.
      await give('node3');
      expect(node.sent, ['contact gardeners node3']);
      expect(find.text('Node node3'), findsOne);

      await tap(tester, 'Add a contact');
      expect(find.textContaining('and keeps it'), findsOne);
      expect(find.textContaining("doesn't keep another"), findsNothing);
      await tap(tester, 'Cancel');
      await give('node8');
      expect(find.text('Node node8'), findsOne);

      // She reads it before she gives the ninth.
      await tap(tester, 'Add a contact');
      expect(find.textContaining("doesn't keep another"), findsOne);
      expect(find.textContaining('and keeps it'), findsNothing);
      await tester.enterText(find.byType(TextField), 'node9');
      await tester.pump();
      await tap(tester, 'Add');
      expect(node.sent.last, 'contact gardeners node9');
      expect(find.text('Node node9'), findsNothing);
      expect(find.text('A contact you gave'), findsNWidgets(8));
    });

    test('the words for giving a contact say when her node tries it', () {
      const kept = 'and keeps it to turn to again when it has too few others.';
      String says(CommunitySubscription s) => addContactWords(s);
      expect(says(_sub()), endsWith('Your node tries it soon, $kept'));
      expect(says(_fromOne()), endsWith('Your node tries it soon, $kept'));
      expect(
        says(_sub(state: SubscriptionState.paused)),
        endsWith('Your node tries it once you resume, $kept'),
      );
      expect(
        says(
          _sub(
            state: SubscriptionState.checking,
            conditions: const [CommunityCondition.noNodeToAsk],
          ),
        ),
        endsWith('Your node asks it at once, $kept'),
      );
    });

    for (final text in [1.0, 1.6]) {
      testWidgets('on a phone, no node to pull from is seen with what to do '
          'about it, and removing a contact fits (text $text)', (tester) async {
        final code = '1a2b3c4d' * 8;
        node.subs = [
          _fromNone(contacts: [code]),
        ];
        await communities.refresh();
        await showOnPhone(
          tester,
          SubscriptionScreen(communities: communities, id: 'gardeners'),
          text: text,
        );
        expect(inView(find.textContaining('Not receiving this')), isTrue);
        // Right under it, so with large text it's a short way down.
        expect(inView(find.text('Add a contact')), text == 1.0);
        final remove = find.byTooltip('Remove Node 1a2b3c4d1a');
        await tester.dragUntilVisible(
          remove,
          find.byType(ListView),
          const Offset(0, -100),
        );
        await turn(tester);
        await tester.tap(remove);
        await turn(tester);
        expect(find.text(code), findsOne);
        expect(inView(find.widgetWithText(TextButton, 'Remove')), isTrue);
        expect(tester.takeException(), isNull);
      });
    }

    test('the words for what a node did, and for the time left', () {
      String did(ContactAnswer answer, [int asks = 1]) =>
          contactWords(CommunityContact('kims', answer, asks: asks));
      expect(did(ContactAnswer.notAsked, 0), 'Not asked yet');
      expect(did(ContactAnswer.noAnswer), 'No answer (asked once)');
      expect(did(ContactAnswer.noAnswer, 3), 'No answer (asked 3 times)');
      expect(did(ContactAnswer.busy, 2), 'Busy (asked twice)');
      expect(
        did(ContactAnswer.notServing),
        "It answered, and isn't serving this community",
      );
      expect(
        did(ContactAnswer.badRecord),
        'It sent a founding record that failed its checks',
      );
      expect(did(ContactAnswer.served), 'It sent the founding record');
      expect(leftWords(null), isNull);
      expect(leftWords(const Duration(minutes: 10)), 'About 10 minutes left');
      expect(leftWords(const Duration(seconds: 80)), 'About a minute left');
      expect(leftWords(const Duration(seconds: 59)), 'Less than a minute left');
      expect(leftWords(Duration.zero), 'Less than a minute left');
      expect(nodeName('0beef5a9e679e6a3'), 'Node 0beef5a9e6');
      for (final end in CheckEnd.values) {
        expect(endWords(end), isNotEmpty);
      }
    });

    test('of two reads, the later one stands, whichever is answered '
        'first', () async {
      node.subs = [checking()];
      node.holdList = Completer<void>();
      final slow = node.holdList!;
      final first = communities.refresh();
      node.holdList = null;
      node.subs = [_sub()];
      await communities.refresh();
      expect(communities.find('gardeners')!.state, SubscriptionState.active);
      slow.complete();
      await first;
      expect(communities.find('gardeners')!.state, SubscriptionState.active);
      expect(communities.checking, isFalse);
    });

    test('a read that fails after a later one was answered marks nothing as '
        'old', () async {
      node.subs = [_sub()];
      node.holdList = Completer<void>();
      final slow = node.holdList!;
      final first = communities.refresh();
      node.holdList = null;
      expect(await communities.refresh(), isTrue);
      slow.completeError(Exception('timed out'));
      expect(await first, isTrue);
      expect(communities.stale, isFalse);
      expect(communities.reachable, isTrue);
    });

    testWidgets('only the screen she sees reads how a check goes, one read '
        'at a time', (tester) async {
      node.subs = [checking()];
      await show(tester, SubscriptionsScreen(communities: communities));
      await tester.tap(find.text('Gardeners'));
      await turn(tester);
      Future<int> readsIn(int times) async {
        final before = node.lists;
        for (var i = 0; i < times; i++) {
          await nextRead(tester);
        }
        return node.lists - before;
      }

      // The list is under the community's page.
      expect(await readsIn(3), 3);
      // Nothing is read behind a dialog, and what she comes back to is read
      // at once.
      await tap(tester, 'Add a contact');
      expect(await readsIn(3), 0);
      var before = node.lists;
      await tap(tester, 'Cancel');
      expect(node.lists - before, 1);
      expect(await readsIn(3), 3);

      // The app lets go of the node in the background, so nothing asks it
      // there.
      void app(List<AppLifecycleState> states) =>
          states.forEach(tester.binding.handleAppLifecycleStateChanged);
      app(const [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
      ]);
      expect(await readsIn(5), 0);
      before = node.lists;
      app(const [
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]);
      await tester.pump();
      await tester.pump();
      expect(node.lists - before, 1);
      expect(await readsIn(3), 3);

      // Once the check is over, it's read every 10 seconds.
      node.ends('gardeners', CheckEnd.subscribed);
      await nextRead(tester);
      expect(find.text('Active'), findsOne);
      expect(await readsIn(10), 3);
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

    testWidgets('an open page follows the node by itself', (tester) async {
      node.subs = [_sub(heldBytes: 5 * _mbBytes, files: 2)];
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      expect(find.text('5.0 MB in 2 files'), findsOne);
      node.subs = [
        _sub(
          heldBytes: 9 * _mbBytes,
          files: 3,
          conditions: const [CommunityCondition.wantsRoom],
        ),
      ];
      await tester.pump(const Duration(seconds: 10));
      await tester.pump();
      expect(find.text('9.0 MB in 3 files'), findsOne);
      expect(find.text('Wants more room than its share'), findsOne);
      // Paused from the computer, say.
      node.subs = [_sub(state: SubscriptionState.paused)];
      await tester.pump(const Duration(seconds: 10));
      await tester.pump();
      expect(find.text('Resume'), findsOne);
    });

    testWidgets('marks what it shows, and stops offering what needs the node, '
        'as soon as the app loses it', (tester) async {
      node.subs = [_sub(heldBytes: 5 * _mbBytes, files: 2)];
      await show(tester, SubscriptionsScreen(communities: communities));
      bool enabled(String text) =>
          tester.widget<ListTile>(find.widgetWithText(ListTile, text)).enabled;

      // The list first, then the community's page over it.
      await reaches(tester, false);
      expect(find.textContaining('This is what it last read'), findsOne);
      expect(find.textContaining('5.0 MB in 2 files'), findsOne);
      await reaches(tester, true);
      expect(find.textContaining('This is what it last read'), findsNothing);
      await tap(tester, 'Gardeners');
      await tap(tester, 'Advanced');
      const needNode = [
        'Pause',
        'Unsubscribe',
        'Limit this community',
        'Add a contact',
      ];
      for (final action in needNode) {
        expect(enabled(action), isTrue, reason: action);
      }
      await reaches(tester, false);
      expect(find.textContaining('This is what it last read'), findsOne);
      expect(find.text('5.0 MB in 2 files'), findsOne);
      for (final action in needNode) {
        expect(enabled(action), isFalse, reason: action);
        await tester.tap(find.text(action), warnIfMissed: false);
        await tester.pump();
      }
      expect(find.byType(AlertDialog), findsNothing);
      // It waits for the app to reach the node, and doesn't ask by itself.
      final lists = node.lists;
      node.offline = false;
      await tester.pump(const Duration(minutes: 1));
      expect(node.lists, lists);

      // Reached again, it reads at once and needs nothing from her.
      node.subs = [_sub(heldBytes: 9 * _mbBytes, files: 3)];
      await reaches(tester, true);
      expect(node.lists - lists, 1);
      expect(find.text('9.0 MB in 3 files'), findsOne);
      expect(find.textContaining('This is what it last read'), findsNothing);
      expect(enabled('Pause'), isTrue);
      expect(node.sent, isEmpty, reason: 'nothing is sent, nothing is queued');
    });

    testWidgets('a change she confirms after the node went is not sent, nor '
        'kept to send later', (tester) async {
      node.subs = [_sub()];
      await show(
        tester,
        SubscriptionScreen(communities: communities, id: 'gardeners'),
      );
      await tap(tester, 'Pause');
      online = false;
      await expectLater(communities.setBudget(1024), throwsException);
      await expectLater(
        communities.addContacts('gardeners', ['kims']),
        throwsException,
      );
      communities.reachabilityChanged();
      await tester.tap(find.widgetWithText(TextButton, 'Pause'));
      await turn(tester);
      expect(
        find.textContaining("Not changed: Your phone can't reach"),
        findsOne,
      );
      await reaches(tester, true);
      await tester.pump(const Duration(seconds: 30));
      expect(node.sent, isEmpty);
      expect(find.text('Active'), findsOne);
    });

    testWidgets('a slow read is waited for, and coming back meanwhile reads '
        'once more after it', (tester) async {
      node.subs = [_sub()];
      await show(tester, SubscriptionsScreen(communities: communities));
      final first = node.holdList = Completer<void>();
      await tester.pump(const Duration(seconds: 10));
      final lists = node.lists;
      for (var i = 0; i < 6; i++) {
        await tester.pump(const Duration(seconds: 10));
      }
      expect(node.lists, lists, reason: 'one read at a time');
      for (final state in const [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      await tester.pump();
      expect(node.lists, lists);
      node.holdList = null;
      node.subs = [_sub(name: 'Gardeners of today')];
      first.complete();
      await tester.pump();
      await tester.pump();
      expect(node.lists - lists, 1);
      expect(find.text('Gardeners of today'), findsOne);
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
