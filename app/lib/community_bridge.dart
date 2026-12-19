/// The screens' [CommunityNode] over the bridge to the owner's node (Doc 44,
/// R4): each call is one request, and nothing is kept to send later.
library;

import 'communities.dart';
import 'node.dart';
import 'src/rust/api/osp.dart' as osp;

class BridgeCommunityNode implements CommunityNode {
  BridgeCommunityNode(this._node);

  final HomeNode _node;

  osp.OspApp get _app => _node.app;

  @override
  Future<List<CommunitySubscription>> subscriptions() async =>
      (await _app.communitySubscriptions()).map(_subscription).toList();

  @override
  Future<CommunitySubscription> subscribe(String code) async =>
      _subscription(await _app.communitySubscribe(code: code));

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
  Future<void> setLimit(String id, int? megabytes) =>
      _app.communitySetLimit(id: id, mb: megabytes);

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

CommunitySubscription _subscription(
  osp.CommunitySub s,
) => CommunitySubscription(
  id: s.id,
  // Until its founding record is held, the code's start stands in.
  name: s.name ?? s.id.substring(0, 10),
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
      },
  ],
  recognizedMember: s.recognizedMember,
);
