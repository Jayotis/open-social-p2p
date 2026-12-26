/// What the tests of the communities' screens share: Kim's node with fixed
/// answers, the subscriptions it gives, and what no screen may say.
library;

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/communities.dart';
import 'package:osp_app/community_membership.dart';

import 'plain_words.dart';

const gb = 1024 * 1024 * 1024;

/// A day in 2026 the tests call now.
final testNow = DateTime.utc(2026, 12, 16, 12);

int _daysAgo(int days) =>
    testNow.subtract(Duration(days: days)).millisecondsSinceEpoch;

CommunitySubscription subscription({
  String id = 'gardeners',
  String name = 'Gardeners',
  SubscriptionState state = SubscriptionState.active,
  CatchUp? catchUp,
  int heldBytes = 0,
  int files = 0,
  int recordsBytes = 0,
  int shareBytes = 5 * gb,
  int? limitMb,
  int days = 21,
  DateTime? since,
  List<CommunityCondition> conditions = const [],
  bool member = false,
  CommunityCheck? check,
  List<String> contacts = const [],
  ShortOfNodes? shortOfNodes,
  CommunityMembership? membership,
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
  membership: membership,
);

CommunitySubscription changed(
  CommunitySubscription s, {
  SubscriptionState? state,
  int? limitMb,
  bool noLimit = false,
  List<String>? contacts,
  CommunityMembership? membership,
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
  membership: membership ?? s.membership,
);

/// Kim's node, with fixed answers: it keeps what she changes, as the node
/// does, and can be out of reach, slow to answer, or refusing. A new
/// subscription is checked through its contacts, which do what the test
/// says.
class FakeNode implements CommunityNode {
  List<CommunitySubscription> subs = [];

  /// The communities she left that it still tells of.
  List<CommunityLeaving> leavings = [];

  /// Whom she might make Writers, as a moderator.
  List<WriterSuggestion> suggested = [];

  /// Set, it says this instead: she isn't a moderator any more, say.
  String? noSuggestions;
  int budgetMb = 10 * 1024;
  int countedBytes = 0;
  bool underFloor = false;
  int? diskFreeBytes = 40 * gb;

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
  }) => change(id, (s) {
    final was = s.check!;
    return subscription(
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
      change(id, (s) => changed(s, state: SubscriptionState.active));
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

  void change(
    String id,
    CommunitySubscription Function(CommunitySubscription) f,
  ) {
    subs = [for (final s in subs) s.id == id ? f(s) : s];
  }

  @override
  Future<CommunityList> list() async {
    if (offline) throw Exception('the node is out of reach');
    lists++;
    final now = CommunityList(List.of(subs), List.of(leavings));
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
    final s = subscription(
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
    change(id, (s) => changed(s, state: SubscriptionState.paused));
  }

  @override
  Future<void> resume(String id) async {
    await _take('resume $id');
    change(id, (s) => changed(s, state: SubscriptionState.active));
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
    change(
      id,
      (s) => !s.isNew
          // It keeps 8, and one of those given again is kept once.
          ? changed(
              s,
              contacts: s.contacts.contains(code) || s.contacts.length >= 8
                  ? s.contacts
                  : [...s.contacts, code],
            )
          : subscription(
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
    change(
      id,
      (s) => changed(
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
    change(
      id,
      (s) => changed(s, limitMb: megabytes, noLimit: megabytes == null),
    );
  }

  @override
  Future<void> setBudget(int megabytes) async {
    await _take('budget $megabytes');
    budgetMb = megabytes;
  }

  /// Her membership of [id], with what one of her changes made of it.
  void _membership(
    String id, {
    bool? vouching,
    MemberRole? role,
    List<WriterOffer>? offers,
  }) => change(id, (s) {
    final was = s.membership!;
    return changed(
      s,
      membership: CommunityMembership(
        standing: was.standing,
        since: was.since,
        again: was.again,
        role: role ?? was.role,
        vouching: vouching ?? was.vouching,
        offers: offers ?? was.offers,
      ),
    );
  });

  @override
  Future<void> setVouching(String id, bool on) async {
    await _take('vouching $id $on');
    _membership(id, vouching: on);
  }

  @override
  Future<void> acceptWriter(String id, String recognition) async {
    await _take('accept $id $recognition');
    _membership(id, role: MemberRole.writer, offers: const []);
  }

  @override
  Future<void> resignWriter(String id) async {
    await _take('resign $id');
    _membership(id, role: MemberRole.reader);
  }

  @override
  Future<List<WriterSuggestion>> writerSuggestions(String id) async {
    if (offline) throw Exception('the node is out of reach');
    if (noSuggestions != null) throw Exception(noSuggestions);
    return List.of(suggested);
  }

  /// They have 14 days to accept it.
  @override
  Future<void> recognizeWriter(String id, String identity) async {
    await _take('recognize $id $identity');
    suggested = [
      for (final s in suggested)
        s.identity != identity
            ? s
            : WriterSuggestion(
                identity: s.identity,
                name: s.name,
                nominators: s.nominators,
                servedHere: s.servedHere,
                offeredUntil: testNow.add(const Duration(days: 14)),
              ),
    ];
  }
}

/// Words no screen of these may use (Doc 44): nothing ranks, scores or
/// compares, promises safety or anonymity, or measures how much a node is
/// on; and a counted figure is never called disk use.
final dishonestWords = RegExp(
  r'\b(rank(ed|ing|s)?|scores?|uptime|progress|leaderboard|safe(ly)?|'
  r'backed up|preserved?|anonymous|anonymity|disk used?|used on (the|your) '
  r'disk)\b|nobody can tell|nothing is signed',
  caseSensitive: false,
);

List<String> shownTexts(WidgetTester tester) => [
  for (final w in tester.widgetList<RichText>(find.byType(RichText)))
    w.text.toPlainText(),
];

void expectHonestWords(WidgetTester tester) {
  expectPlainWords(tester);
  final found = [
    for (final text in shownTexts(tester))
      if (dishonestWords.hasMatch(text)) text,
  ];
  expect(found, isEmpty, reason: 'words these screens must not use');
}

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

/// Lets a dialog or a page come or go. A screen with something under way
/// on it never settles by itself.
Future<void> turn(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pump();
}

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
