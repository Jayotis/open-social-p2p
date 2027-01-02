/// The screens' [CommunityNode] over the bridge to the owner's node (Doc 44,
/// R4): each call is one request, and nothing is kept to send later.
library;

import 'communities.dart';
import 'community_membership.dart';
import 'node.dart';
import 'src/rust/api/osp.dart' as osp;

class BridgeCommunityNode implements CommunityNode {
  BridgeCommunityNode(this._node);

  final HomeNode _node;

  osp.OspApp get _app => _node.app;

  @override
  Future<CommunityList> list() async {
    final list = await _app.communitySubscriptions();
    return CommunityList(
      [for (final s in list.subscriptions) _subscription(s)],
      [for (final left in list.leavings) _leaving(left)],
    );
  }

  @override
  Future<CommunityCode> readCode(String text) async {
    final code = await _app.communityCode(code: text);
    return CommunityCode(code.id, code.nodes, code.post, code.reply);
  }

  @override
  Future<CommunitySubscription> subscribe(String code) async =>
      _subscription(await _app.communitySubscribe(code: code));

  @override
  Future<CommunityCheck?> check(String id) async =>
      _check(await _app.communityCheck(id: id));

  @override
  Future<CommunityCheck?> cancelCheck(String id) async =>
      _check(await _app.communityCancelCheck(id: id));

  @override
  Future<void> pause(String id) => _app.communityPause(id: id);

  @override
  Future<void> resume(String id) => _app.communityResume(id: id);

  @override
  Future<void> unsubscribe(String id) => _app.communityUnsubscribe(id: id);

  @override
  Future<void> addContact(String id, String code) =>
      _app.communityAddContact(id: id, endpoint: code);

  @override
  Future<void> removeContact(String id, String code) =>
      _app.communityRemoveContact(id: id, endpoint: code);

  @override
  Future<void> setLimit(String id, int? megabytes) =>
      _app.communitySetLimit(id: id, mb: megabytes);

  @override
  Future<void> setVouching(String id, bool on) =>
      _app.communitySetVouching(id: id, vouch: on);

  @override
  Future<void> acceptWriter(String id, String recognition) =>
      _app.communityAcceptWriter(id: id, recognition: recognition);

  @override
  Future<void> resignWriter(String id) => _app.communityResignWriter(id: id);

  @override
  Future<List<WriterSuggestion>> writerSuggestions(String id) async => [
    for (final s in await _app.communityWriterSuggestions(id: id))
      WriterSuggestion(
        identity: s.identity,
        name: s.name,
        nominators: s.nominators,
        servedHere: s.servedHere,
        offeredUntil: _time(s.offeredUntilMs),
      ),
  ];

  @override
  Future<void> recognizeWriter(String id, String identity) =>
      _app.communityRecognizeWriter(id: id, identity: identity);

  @override
  Future<CommunityBudget> budget() async =>
      _budget(await _app.communityBudget());

  @override
  Future<void> setBudget(int megabytes) async {
    await _app.communitySetBudget(mb: megabytes);
  }

  /// Free disk comes from the node's status, as today (Doc 44, R4).
  CommunityBudget _budget(osp.CommunityBudgetState b) => CommunityBudget(
    budgetMb: b.budgetMb,
    countedBytes: b.countedBytes.toInt(),
    underFloor: b.underFloor,
    diskFreeBytes: _node.status?.diskFreeBytes?.toInt(),
  );
}

DateTime? _time(num? ms) =>
    ms == null ? null : DateTime.fromMillisecondsSinceEpoch(ms.toInt());

CommunitySubscription _subscription(
  osp.CommunitySub s,
) => CommunitySubscription(
  id: s.id,
  name: communityName(s.id, s.name),
  state: switch (s.state) {
    osp.CommunityState.checking => SubscriptionState.checking,
    osp.CommunityState.active => SubscriptionState.active,
    osp.CommunityState.paused => SubscriptionState.paused,
  },
  sinceMs: s.sinceMs.toInt(),
  catchUp: switch (s.catchUp) {
    null => null,
    osp.CommunityCatchUp.synchronizing => CatchUp.synchronizing,
    osp.CommunityCatchUp.unavailable => CatchUp.unavailable,
    osp.CommunityCatchUp.outOfDate => CatchUp.outOfDate,
  },
  heldBytes: s.heldBytes.toInt(),
  files: s.files.toInt(),
  recordsBytes: s.recordsBytes.toInt(),
  shareBytes: s.shareBytes.toInt(),
  limitMb: s.limitMb,
  conditions: [
    for (final c in s.conditions)
      switch (c) {
        osp.CommunityConditionKind.recordsNeedRoom =>
          CommunityCondition.recordsNeedRoom,
        osp.CommunityConditionKind.outOfDate => CommunityCondition.outOfDate,
        osp.CommunityConditionKind.wantsRoom => CommunityCondition.wantsRoom,
        osp.CommunityConditionKind.recentHistoryOnly =>
          CommunityCondition.recentHistoryOnly,
        osp.CommunityConditionKind.ownPostNoRoom =>
          CommunityCondition.ownPostNoRoom,
        osp.CommunityConditionKind.diskNearlyFull =>
          CommunityCondition.diskNearlyFull,
        osp.CommunityConditionKind.earlierLeavingUnsettled =>
          CommunityCondition.earlierLeavingUnsettled,
        osp.CommunityConditionKind.membershipRecordsNotBack =>
          CommunityCondition.membershipRecordsNotBack,
        osp.CommunityConditionKind.noNodeToAsk =>
          CommunityCondition.noNodeToAsk,
        osp.CommunityConditionKind.noNodeToPullFrom =>
          CommunityCondition.noNodeToPullFrom,
        osp.CommunityConditionKind.oneNodeToPullFrom =>
          CommunityCondition.oneNodeToPullFrom,
      },
  ],
  recognizedMember: s.recognizedMember,
  check: _check(s.check),
  contacts: s.contacts,
  shortOfNodes: switch (s.shortOfNodes) {
    null => null,
    final seen => ShortOfNodes(
      lasted: Duration(milliseconds: seen.forMs.toInt()),
      tried: seen.tried,
    ),
  },
  membership: switch (s.membership) {
    null => null,
    final m => _membership(m),
  },
);

CommunityMembership _membership(osp.CommunityMembershipState m) =>
    CommunityMembership(
      standing: switch (m.standing) {
        osp.CommunityStanding.member => MembershipStanding.member,
        osp.CommunityStanding.lapsed => MembershipStanding.lapsed,
        osp.CommunityStanding.withdrawn => MembershipStanding.withdrawn,
        osp.CommunityStanding.restricted => MembershipStanding.restricted,
        osp.CommunityStanding.pending => MembershipStanding.pending,
        osp.CommunityStanding.never => MembershipStanding.never,
        osp.CommunityStanding.unknown => MembershipStanding.unknown,
      },
      since: _time(m.sinceMs),
      again: _time(m.againMs),
      role: switch (m.role) {
        null => null,
        osp.CommunityRole.reader => MemberRole.reader,
        osp.CommunityRole.writer => MemberRole.writer,
        osp.CommunityRole.moderator => MemberRole.moderator,
        osp.CommunityRole.founder => MemberRole.founder,
      },
      vouching: m.vouching,
      offers: [
        for (final o in m.offers)
          WriterOffer(
            recognition: o.recognition,
            openUntil: _time(o.openUntilMs)!,
            moderatorName: o.moderatorName,
          ),
      ],
    );

CommunityLeaving _leaving(osp.CommunityLeft left) => CommunityLeaving(
  id: left.id,
  name: communityName(left.id, left.name),
  state: switch (left.state) {
    osp.CommunityLeavingState.delivering => LeavingState.delivering,
    osp.CommunityLeavingState.gaveUp => LeavingState.gaveUp,
    osp.CommunityLeavingState.unsettled => LeavingState.unsettled,
    osp.CommunityLeavingState.unknown => LeavingState.unknown,
  },
  confirmed: left.confirmed,
);

CommunityCheck? _check(osp.CommunityCheckState? c) => c == null
    ? null
    : CommunityCheck(
        id: c.id,
        left: switch (c.leftMs) {
          null => null,
          final ms => Duration(milliseconds: ms.toInt()),
        },
        afterPause: c.afterPause,
        contacts: [
          for (final contact in c.contacts)
            CommunityContact(contact.code, switch (contact.answer) {
              osp.CommunityContactAnswer.notAsked => ContactAnswer.notAsked,
              osp.CommunityContactAnswer.noAnswer => ContactAnswer.noAnswer,
              osp.CommunityContactAnswer.busy => ContactAnswer.busy,
              osp.CommunityContactAnswer.notServing => ContactAnswer.notServing,
              osp.CommunityContactAnswer.badRecord => ContactAnswer.badRecord,
              osp.CommunityContactAnswer.served => ContactAnswer.served,
            }, asks: contact.asks),
        ],
        asked: c.asked,
        ended: switch (c.ended) {
          null => null,
          osp.CommunityCheckEnd.subscribed => CheckEnd.subscribed,
          osp.CommunityCheckEnd.timedOut => CheckEnd.timedOut,
          osp.CommunityCheckEnd.cancelled => CheckEnd.cancelled,
          osp.CommunityCheckEnd.noRoom => CheckEnd.noRoom,
        },
      );
