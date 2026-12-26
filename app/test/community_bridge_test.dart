import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/communities.dart'
    hide CommunityCode, CommunityContact, CommunityList;
import 'package:osp_app/community_bridge.dart';
import 'package:osp_app/community_membership.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/community_budget_screen.dart';
import 'package:osp_app/screens/front_page_tab.dart';
import 'package:osp_app/screens/node_summary_screen.dart';
import 'package:osp_app/screens/subscribe_sheet.dart';
import 'package:osp_app/screens/subscriptions_screen.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

import 'plain_words.dart';

const _gb = 1024 * 1024 * 1024;
const _gardeners =
    '1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e';
const _birds =
    '2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f2f';

/// The Rust side, as far as communities go: Kim's node, which answers with
/// its own figures and keeps what she changes.
class FakeApp implements OspApp {
  List<CommunitySub> subs = [];
  List<CommunityLeft> leavings = [];
  List<CommunityWriterSuggestion> suggested = [];
  int budgetMb = 10 * 1024;
  int countedBytes = 3328599654;
  bool underFloor = false;
  final sent = <String>[];

  /// The phone can't reach the node.
  bool offline = false;

  @override
  Future<NodeStatus> status() async => offline
      ? throw Exception('the node is out of reach')
      : NodeStatus(
          name: 'Kim',
          version: '0.1.0',
          uptimeSecs: 3600,
          follows: 2,
          followers: 1,
          devices: 1,
          diskFreeBytes: 40 * _gb,
          relayConnected: true,
          problems: const [],
          path: 'direct',
          trustRequests: 0,
          replyRequests: 0,
          activityUnread: 0,
          communityActivityUnread: 0,
          overTor: false,
          torStarting: false,
          hostedPosts: 0,
          servedLatelyBytes: 0,
          spaceBytes: 0,
          lookedForPeople: true,
        );

  @override
  Future<CommunityList> communitySubscriptions() async => offline
      ? throw Exception('the node is out of reach')
      : CommunityList(subscriptions: subs, leavings: leavings);

  @override
  Future<void> communitySetVouching({
    required String id,
    required bool vouch,
  }) async => sent.add('vouching $id $vouch');

  @override
  Future<void> communityAcceptWriter({
    required String id,
    required String recognition,
  }) async => sent.add('accept $id $recognition');

  @override
  Future<void> communityResignWriter({required String id}) async =>
      sent.add('resign $id');

  @override
  Future<List<CommunityWriterSuggestion>> communityWriterSuggestions({
    required String id,
  }) async {
    sent.add('suggestions $id');
    return suggested;
  }

  @override
  Future<void> communityRecognizeWriter({
    required String id,
    required String identity,
  }) async => sent.add('recognize $id $identity');

  @override
  Future<CommunityBudgetState> communityBudget() async => CommunityBudgetState(
    budgetMb: budgetMb,
    countedBytes: countedBytes,
    underFloor: underFloor,
  );

  @override
  Future<CommunitySub> communitySubscribe({required String code}) async {
    sent.add('subscribe $code');
    return subs.first;
  }

  /// Reads it as the Rust side does, for the codes the tests use.
  @override
  Future<CommunityCode> communityCode({required String code}) async {
    final [id, ...nodes] = code.split(' ');
    if (id.length != 64) throw Exception("that isn't a community's code");
    return CommunityCode(id: id, nodes: nodes);
  }

  CommunityCheckState? checked;

  @override
  Future<CommunityCheckState?> communityCheck({required String id}) async {
    sent.add('check $id');
    return checked;
  }

  @override
  Future<CommunityCheckState?> communityCancelCheck({
    required String id,
  }) async {
    sent.add('cancel $id');
    return checked;
  }

  @override
  Future<void> communityPause({required String id}) async =>
      sent.add('pause $id');

  @override
  Future<void> communityResume({required String id}) async =>
      sent.add('resume $id');

  @override
  Future<void> communityUnsubscribe({required String id}) async =>
      sent.add('unsubscribe $id');

  @override
  Future<void> communityAddContact({
    required String id,
    required String endpoint,
  }) async => sent.add('contact $id $endpoint');

  @override
  Future<void> communityRemoveContact({
    required String id,
    required String endpoint,
  }) async => sent.add('remove $id $endpoint');

  @override
  Future<void> communitySetLimit({required String id, int? mb}) async =>
      sent.add('limit $id $mb');

  @override
  Future<CommunityBudgetState> communitySetBudget({required int mb}) async {
    sent.add('budget $mb');
    budgetMb = mb;
    return communityBudget();
  }

  @override
  Future<DiscoverPage> emergingGroups({
    required bool dismissed,
    required int page,
  }) async => const DiscoverPage(groups: [], dismissed: [], more: false);

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

CommunitySub _sub({
  String id = _gardeners,
  String? name = 'Gardeners',
  CommunityState state = CommunityState.active,
  CommunityCatchUp? catchUp,
  List<CommunityConditionKind> conditions = const [],
  bool recognizedMember = false,
  int? limitMb,
  CommunityCheckState? check,
  List<String> contacts = const [],
  CommunityShortOfNodes? shortOfNodes,
  CommunityMembershipState? membership,
}) => CommunitySub(
  id: id,
  name: name,
  state: state,
  catchUp: catchUp,
  sinceMs: 1796904000000,
  heldBytes: 3 * _gb,
  files: 700,
  recordsBytes: 100 * 1024 * 1024,
  shareBytes: 5 * _gb,
  limitMb: limitMb,
  conditions: conditions,
  recognizedMember: recognizedMember,
  check: check,
  contacts: contacts,
  shortOfNodes: shortOfNodes,
  membership: membership,
);

void main() {
  late Directory root;
  late FakeApp app;
  late HomeNode node;

  setUp(() async {
    root = Directory.systemTemp.createTempSync('community_bridge_test');
    app = FakeApp();
    node = HomeNode.forTests(
      app,
      UploadsFolder(
        Directory('${root.path}/uploads'),
        pickerDir: Directory('${root.path}/cache'),
      ),
    );
    node.paired = const NodeInfo(
      name: 'Kim',
      identity: 'id-Kim',
      paired: '2026-11-21T00:00:00Z',
    );
    await node.checkStatus();
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  Future<void> show(WidgetTester tester, Widget screen) async {
    await tester.pumpWidget(MaterialApp(home: screen));
    await tester.pumpAndSettle();
  }

  test("the screens get the node's own figures and named conditions", () async {
    app.subs = [
      _sub(
        catchUp: CommunityCatchUp.outOfDate,
        conditions: const [
          CommunityConditionKind.ownPostNoRoom,
          CommunityConditionKind.membershipRecordsNotBack,
        ],
        recognizedMember: true,
        limitMb: 100,
      ),
      _sub(id: _birds, name: null, state: CommunityState.checking),
    ];
    final bridge = BridgeCommunityNode(node);
    final [gardeners, birds] = (await bridge.list()).subscriptions;
    expect(gardeners.id, _gardeners);
    expect(gardeners.name, 'Gardeners');
    expect(gardeners.state, SubscriptionState.active);
    expect(gardeners.catchUp, CatchUp.outOfDate);
    expect(gardeners.sinceMs, 1796904000000);
    expect(gardeners.heldBytes, 3 * _gb);
    expect(gardeners.files, 700);
    expect(gardeners.recordsBytes, 100 * 1024 * 1024);
    expect(gardeners.shareBytes, 5 * _gb);
    expect(gardeners.limitMb, 100);
    expect(gardeners.conditions, [
      CommunityCondition.ownPostNoRoom,
      CommunityCondition.membershipRecordsNotBack,
    ]);
    expect(gardeners.recognizedMember, isTrue);
    // Before its founding record is held, the code's start stands in.
    expect(birds.name, '2f2f2f2f2f');
    expect(birds.state, SubscriptionState.checking);
    expect(birds.recognizedMember, isFalse);

    // Free disk is the status answer's, as today (Doc 44, R4).
    final b = await bridge.budget();
    expect(b.budgetMb, 10 * 1024);
    expect(b.countedBytes, 3328599654);
    expect(b.underFloor, isFalse);
    expect(b.diskFreeBytes, 40 * _gb);
  });

  test("a check comes over whole, with each contact's own answer", () async {
    const answers = {
      CommunityContactAnswer.notAsked: ContactAnswer.notAsked,
      CommunityContactAnswer.noAnswer: ContactAnswer.noAnswer,
      CommunityContactAnswer.busy: ContactAnswer.busy,
      CommunityContactAnswer.notServing: ContactAnswer.notServing,
      CommunityContactAnswer.badRecord: ContactAnswer.badRecord,
      CommunityContactAnswer.served: ContactAnswer.served,
    };
    expect(answers, hasLength(CommunityContactAnswer.values.length));
    final open = CommunityCheckState(
      id: _birds,
      leftMs: 420000,
      afterPause: false,
      contacts: [
        for (final (n, answer) in CommunityContactAnswer.values.indexed)
          CommunityContact(code: 'node$n', answer: answer, asks: n),
      ],
      asked: 5,
    );
    app.subs = [
      _sub(id: _birds, state: CommunityState.checking, check: open),
      _sub(
        state: CommunityState.checking,
        conditions: const [CommunityConditionKind.noNodeToAsk],
        check: const CommunityCheckState(
          id: _gardeners,
          afterPause: true,
          contacts: [],
          asked: 3,
        ),
      ),
    ];
    final bridge = BridgeCommunityNode(node);
    final [birds, gardeners] = (await bridge.list()).subscriptions;
    expect(birds.isNew, isTrue);
    expect(birds.check!.left, const Duration(minutes: 7));
    expect(birds.check!.asked, 5);
    expect(birds.check!.ended, isNull);
    for (final (n, contact) in birds.check!.contacts.indexed) {
      expect(contact.code, 'node$n');
      expect(contact.answer, answers[CommunityContactAnswer.values[n]]);
      expect(contact.asks, n);
    }
    // One after a pause for room isn't new, so it's never cancelled.
    expect(gardeners.isNew, isFalse);
    expect(gardeners.check!.left, isNull);
    expect(gardeners.check!.asked, 3);
    expect(gardeners.noNodeToAsk, isTrue);

    const ends = {
      CommunityCheckEnd.subscribed: CheckEnd.subscribed,
      CommunityCheckEnd.timedOut: CheckEnd.timedOut,
      CommunityCheckEnd.cancelled: CheckEnd.cancelled,
      CommunityCheckEnd.noRoom: CheckEnd.noRoom,
    };
    expect(ends, hasLength(CommunityCheckEnd.values.length));
    for (final MapEntry(key: from, value: to) in ends.entries) {
      app.checked = CommunityCheckState(
        id: _birds,
        afterPause: false,
        contacts: const [],
        asked: 1,
        ended: from,
      );
      expect((await bridge.check(_birds))!.ended, to);
      expect((await bridge.cancelCheck(_birds))!.ended, to);
    }
    app.checked = null;
    expect(await bridge.check(_birds), isNull);
    // Cancelling is a request of its own, never the one that leaves.
    expect(app.sent.toSet(), {'check $_birds', 'cancel $_birds'});
  });

  test('contacts and what a node short of nodes saw come over', () async {
    app.subs = [
      _sub(
        contacts: const ['alices', 'kims'],
        conditions: const [CommunityConditionKind.noNodeToPullFrom],
        shortOfNodes: const CommunityShortOfNodes(
          nodes: 0,
          forMs: 5400000,
          tried: 5,
        ),
      ),
      _sub(
        id: _birds,
        conditions: const [CommunityConditionKind.oneNodeToPullFrom],
        shortOfNodes: const CommunityShortOfNodes(
          nodes: 1,
          forMs: 180000000,
          tried: 2,
        ),
      ),
    ];
    final bridge = BridgeCommunityNode(node);
    final [gardeners, birds] = (await bridge.list()).subscriptions;
    expect(gardeners.contacts, ['alices', 'kims']);
    expect(gardeners.conditions, [CommunityCondition.noNodeToPullFrom]);
    expect(gardeners.notReceiving, isTrue);
    expect(gardeners.fromOneNode, isFalse);
    expect(gardeners.shortOfNodes!.tried, 5);
    expect(gardeners.shortOfNodes!.lasted, const Duration(minutes: 90));
    expect(birds.contacts, isEmpty);
    expect(birds.conditions, [CommunityCondition.oneNodeToPullFrom]);
    expect(birds.notReceiving, isFalse);
    expect(birds.fromOneNode, isTrue);
    expect(birds.shortOfNodes!.lasted, const Duration(hours: 50));
    // With enough nodes, or from an older node, there's neither.
    app.subs = [_sub()];
    final [enough] = (await bridge.list()).subscriptions;
    expect(enough.shortOfNodes, isNull);
    expect(enough.notReceiving || enough.fromOneNode, isFalse);
  });

  test('where she stands, and what she left, come over as the node says '
      'them', () async {
    const standings = {
      CommunityStanding.member: MembershipStanding.member,
      CommunityStanding.lapsed: MembershipStanding.lapsed,
      CommunityStanding.withdrawn: MembershipStanding.withdrawn,
      CommunityStanding.restricted: MembershipStanding.restricted,
      CommunityStanding.pending: MembershipStanding.pending,
      CommunityStanding.never: MembershipStanding.never,
      CommunityStanding.unknown: MembershipStanding.unknown,
    };
    expect(standings, hasLength(CommunityStanding.values.length));
    const roles = {
      null: null,
      CommunityRole.reader: MemberRole.reader,
      CommunityRole.writer: MemberRole.writer,
      CommunityRole.moderator: MemberRole.moderator,
      CommunityRole.founder: MemberRole.founder,
    };
    expect(roles, hasLength(CommunityRole.values.length + 1));
    final bridge = BridgeCommunityNode(node);
    Future<CommunityMembership?> reads(CommunityMembershipState? says) async {
      app.subs = [_sub(membership: says)];
      return (await bridge.list()).subscriptions.single.membership;
    }

    for (final MapEntry(key: from, value: to) in standings.entries) {
      final m = await reads(
        CommunityMembershipState(
          standing: from,
          vouching: true,
          offers: const [],
        ),
      );
      expect(m!.standing, to);
      expect((m.since, m.again, m.role, m.vouching), (null, null, null, true));
      expect(m.offers, isEmpty);
    }
    for (final MapEntry(key: from, value: to) in roles.entries) {
      final m = await reads(
        CommunityMembershipState(
          standing: CommunityStanding.withdrawn,
          sinceMs: 1796904000000,
          againMs: 1796990400000,
          role: from,
          vouching: false,
          offers: const [
            CommunityWriterOffer(
              recognition: 'bobs-offer',
              moderator: 'bobs',
              moderatorName: 'Bob',
              openUntilMs: 1798113600000,
            ),
          ],
        ),
      );
      expect(m!.role, to);
      expect(m.since!.toUtc(), DateTime.utc(2026, 12, 10, 12));
      expect(m.again!.toUtc(), DateTime.utc(2026, 12, 11, 12));
      expect(m.vouching, isFalse);
      final offer = m.offers.single;
      expect(offer.recognition, 'bobs-offer');
      expect(offer.moderatorName, 'Bob');
      expect(offer.openUntil.toUtc(), DateTime.utc(2026, 12, 24, 12));
    }
    // An older node doesn't say.
    expect(await reads(null), isNull);

    const states = {
      CommunityLeavingState.delivering: LeavingState.delivering,
      CommunityLeavingState.gaveUp: LeavingState.gaveUp,
      CommunityLeavingState.unsettled: LeavingState.unsettled,
      CommunityLeavingState.unknown: LeavingState.unknown,
    };
    expect(states, hasLength(CommunityLeavingState.values.length));
    app.leavings = [
      for (final state in states.keys)
        CommunityLeft(id: _birds, name: 'Birds', state: state, confirmed: 0),
      // Its founding record is gone from the node already.
      const CommunityLeft(
        id: _birds,
        state: CommunityLeavingState.gaveUp,
        confirmed: 2,
      ),
    ];
    final left = (await bridge.list()).leavings;
    expect(
      [for (final l in left) l.state],
      [...states.values, LeavingState.gaveUp],
    );
    expect(left.first.id, _birds);
    expect(left.first.name, 'Birds');
    expect(left.last.name, '2f2f2f2f2f');
    expect((left.first.confirmed, left.last.confirmed), (0, 2));
  });

  test('what she does as a member goes to the node as she asked it', () async {
    final bridge = BridgeCommunityNode(node);
    await bridge.setVouching(_gardeners, false);
    await bridge.setVouching(_gardeners, true);
    await bridge.acceptWriter(_gardeners, 'bobs-offer');
    await bridge.resignWriter(_gardeners);
    app.suggested = const [
      CommunityWriterSuggestion(
        identity: 'alices',
        name: 'Alice',
        nominators: 2,
        servedHere: true,
        offeredUntilMs: 1798113600000,
      ),
      CommunityWriterSuggestion(
        identity: 'kims',
        nominators: 0,
        servedHere: false,
      ),
    ];
    final [alice, kim] = await bridge.writerSuggestions(_gardeners);
    expect(
      (alice.identity, alice.name, alice.nominators, alice.servedHere),
      ('alices', 'Alice', 2, true),
    );
    expect(alice.offeredUntil!.toUtc(), DateTime.utc(2026, 12, 24, 12));
    expect(
      (kim.identity, kim.name, kim.nominators, kim.servedHere),
      ('kims', null, 0, false),
    );
    expect(kim.offeredUntil, isNull);
    await bridge.recognizeWriter(_gardeners, 'kims');
    expect(app.sent, [
      'vouching $_gardeners false',
      'vouching $_gardeners true',
      'accept $_gardeners bobs-offer',
      'resign $_gardeners',
      'suggestions $_gardeners',
      'recognize $_gardeners kims',
    ]);
  });

  test('each change goes to the node as she asked it', () async {
    app.subs = [_sub()];
    final bridge = BridgeCommunityNode(node);
    await bridge.subscribe('$_gardeners nodecode');
    await bridge.pause(_gardeners);
    await bridge.resume(_gardeners);
    await bridge.addContact(_gardeners, 'nodecode');
    await bridge.removeContact(_gardeners, 'nodecode');
    await bridge.setLimit(_gardeners, 100);
    await bridge.setLimit(_gardeners, null);
    await bridge.setBudget(2048);
    await bridge.unsubscribe(_gardeners);
    expect(app.sent, [
      'subscribe $_gardeners nodecode',
      'pause $_gardeners',
      'resume $_gardeners',
      'contact $_gardeners nodecode',
      'remove $_gardeners nodecode',
      'limit $_gardeners 100',
      'limit $_gardeners null',
      'budget 2048',
      'unsubscribe $_gardeners',
    ]);
  });

  testWidgets('with the Front Page off, Your node has no communities row', (
    tester,
  ) async {
    await show(tester, NodeSummaryScreen(node: node, open: (_) {}));
    expect(find.textContaining('Communities'), findsNothing);
  });

  testWidgets('with it on, Your node has the row, and it opens the budget', (
    tester,
  ) async {
    node.setFrontPage(true);
    Widget? opened;
    await show(
      tester,
      NodeSummaryScreen(node: node, open: (screen) => opened = screen),
    );
    expect(find.text('Communities: 3.1 of 10 GB'), findsOne);
    expectPlainWords(tester);
    await tester.ensureVisible(find.text('Communities: 3.1 of 10 GB'));
    await tester.tap(find.text('Communities: 3.1 of 10 GB'));
    expect(opened, isA<CommunityBudgetScreen>());
  });

  testWidgets('the Front Page opens Subscriptions', (tester) async {
    node.setFrontPage(true);
    Widget? opened;
    await show(
      tester,
      Scaffold(
        body: FrontPageTab(node: node, open: (screen) => opened = screen),
      ),
    );
    expect(find.text('Subscriptions'), findsOne);
    expectPlainWords(tester);
    await tester.tap(find.text('Subscriptions'));
    expect(opened, isA<SubscriptionsScreen>());
  });

  testWidgets('an open page follows what the app finds of the node', (
    tester,
  ) async {
    app.subs = [_sub()];
    await show(
      tester,
      SubscriptionScreen(communities: node.communities, id: _gardeners),
    );
    bool canPause() =>
        tester.widget<ListTile>(find.widgetWithText(ListTile, 'Pause')).enabled;
    expect(canPause(), isTrue);
    app.offline = true;
    // The app's own look at the node, every 20 seconds.
    await node.checkStatus();
    await tester.pump();
    expect(find.textContaining('This is what it last read'), findsOne);
    expect(canPause(), isFalse);
    app.offline = false;
    await node.checkStatus();
    await tester.pumpAndSettle();
    expect(find.textContaining('This is what it last read'), findsNothing);
    expect(canPause(), isTrue);
    expect(app.sent, isEmpty);
  });

  testWidgets('a code opens the sheet, and nothing is sent before it', (
    tester,
  ) async {
    await show(tester, SubscriptionsScreen(communities: node.communities));
    await tester.tap(find.byTooltip('Subscribe with a code'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), ' $_gardeners ');
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.byType(SubscribeSheet), findsOne);
    expect(
      tester.widget<SubscribeSheet>(find.byType(SubscribeSheet)).code.text,
      _gardeners,
    );
    expect(app.sent, isEmpty);
  });

  testWidgets('a mistyped code is told of before the sheet', (tester) async {
    await show(tester, SubscriptionsScreen(communities: node.communities));
    await tester.tap(find.byTooltip('Subscribe with a code'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'gardeners');
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.textContaining("that isn't a community's code"), findsOne);
    expect(find.byType(SubscribeSheet), findsNothing);
    expect(app.sent, isEmpty);
  });
}
