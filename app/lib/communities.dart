/// Communities as the phone knows them (P12 stage 4.7, Doc 44): the owner's
/// subscriptions and her one budget for them. The node does all the work;
/// the phone shows what the node last said and carries her decisions.
///
/// Nothing here talks to the node itself. [CommunityNode] is what the
/// screens need from it (Doc 44, R4), and the bridge will provide it once
/// the node's own requests for it are settled; until then the screens are
/// built and tested against fixed answers.
library;

import 'package:flutter/foundation.dart';

import 'format.dart';

/// What a subscription's node does for its community.
enum SubscriptionState {
  /// Reading and checking the founding record, and nothing else.
  checking,

  /// Pulling, fetching and serving.
  active,

  /// No network work for it; what's held is kept.
  paused,
}

/// Why a subscription shows nothing yet.
enum CatchUp {
  /// Reading its records from other subscribers' nodes.
  synchronizing,

  /// None of them answered in the last round; still trying.
  unavailable,

  /// An essential record found no room.
  outOfDate,
}

/// Something the owner should know about a subscription, as the node names
/// it. The node reports the condition and the app writes the words (Doc 44,
/// R2).
enum CommunityCondition {
  /// Its records alone need more room than its share: the node paused it.
  recordsNeedRoom,

  /// An essential record found no room.
  outOfDate,

  /// A wanted file doesn't fit its share.
  wantsRoom,

  /// The oldest membership vouchers went for room.
  recentHistoryOnly,

  /// Her own post's record found no room.
  ownPostNoRoom,

  /// The node's disk has less free than its floor.
  diskNearlyFull,

  /// A membership record signed on another of her devices hasn't reached
  /// this node. Stage 5.7 words it.
  earlierLeavingUnsettled,

  /// Her own membership records aren't all back on this node. Stage 5.7
  /// words it.
  membershipRecordsNotBack,
}

/// One community she subscribed to, as the node's list gives it. Every
/// figure is the node's: the app computes none of its own (Doc 44, R5).
@immutable
class CommunitySubscription {
  const CommunitySubscription({
    required this.id,
    required this.name,
    required this.state,
    required this.sinceMs,
    this.catchUp,
    this.heldBytes = 0,
    this.files = 0,
    this.recordsBytes = 0,
    this.shareBytes = 0,
    this.limitMb,
    this.conditions = const [],
    this.recognizedMember = false,
  });

  final String id;
  final String name;
  final SubscriptionState state;

  /// When she subscribed, in Unix milliseconds.
  final int sinceMs;

  /// Set while it shows nothing yet.
  final CatchUp? catchUp;

  /// Bytes of its files the node holds for it, counted against the budget.
  final int heldBytes;

  /// How many files those are.
  final int files;

  /// Bytes of its records the node keeps, counted against the budget.
  final int recordsBytes;

  /// Its share of the budget now.
  final int shareBytes;

  /// Her own cap on it, in megabytes. Null: none.
  final int? limitMb;

  final List<CommunityCondition> conditions;

  /// Whether she's a recognized member, so that unsubscribing would sign a
  /// public withdrawal.
  final bool recognizedMember;
}

/// Megabytes as the node counts a limit, in bytes.
const _mb = 1024 * 1024;

/// A gigabyte as the budget screen asks for one, in megabytes.
const mbInGb = 1024;

/// The one budget for all communities, and what the node says of its disk.
@immutable
class CommunityBudget {
  const CommunityBudget({
    required this.budgetMb,
    required this.countedBytes,
    required this.underFloor,
    this.diskFreeBytes,
  });

  /// Her limit for all communities together, in megabytes.
  final int budgetMb;

  /// What the node's accounting charges all of them now. It isn't what's on
  /// the disk.
  final int countedBytes;

  /// Free disk space is under the node's floor: community copies are let
  /// go and nothing is fetched.
  final bool underFloor;

  /// What the node's disk really has free, as the node measures it. Null
  /// when it didn't say.
  final int? diskFreeBytes;

  int get budgetBytes => budgetMb * _mb;
}

/// What the screens need from the owner's node (Doc 44, R4). Every call is
/// one request; it returns when the node answered and throws when the node
/// refused or couldn't be reached. Nothing is queued.
abstract class CommunityNode {
  Future<List<CommunitySubscription>> subscriptions();

  /// Starts a subscription from a community's code. The answer is the
  /// subscription as it begins, Checking.
  Future<CommunitySubscription> subscribe(String code);

  Future<void> pause(String id);
  Future<void> resume(String id);
  Future<void> unsubscribe(String id);

  /// A node to reach this community through, by its code.
  Future<void> addContact(String id, String code);

  /// Her cap on one community, in megabytes. Null: none.
  Future<void> setLimit(String id, int? megabytes);

  Future<CommunityBudget> budget();

  /// Applied at once on the node, and saved there.
  Future<void> setBudget(int megabytes);
}

/// What the phone last read of her communities, and whether it can act now.
class Communities extends ChangeNotifier {
  Communities(this._node, {required this.online, DateTime Function()? now})
    : _now = now ?? DateTime.now;

  final CommunityNode _node;

  /// Whether the app reaches the node, as the rest of the app knows it.
  final bool Function() online;
  final DateTime Function() _now;

  /// Null until the node answered once.
  List<CommunitySubscription>? subscriptions;
  CommunityBudget? budget;

  /// When the node last answered.
  DateTime? readAt;

  /// The last read failed: what's shown is the last state read, and it's
  /// marked as that.
  bool stale = false;

  /// Whether the phone reaches the node now, as far as it knows. Subscribing
  /// and unsubscribing are only offered then (Doc 44, R5).
  bool get reachable => online() && !stale;

  DateTime get now => _now();

  CommunitySubscription? find(String id) {
    for (final s in subscriptions ?? const <CommunitySubscription>[]) {
      if (s.id == id) return s;
    }
    return null;
  }

  /// Reads the list and the budget again. True if the node answered.
  Future<bool> refresh() async {
    try {
      final subs = await _node.subscriptions();
      final b = await _node.budget();
      subscriptions = subs;
      budget = b;
      readAt = _now();
      stale = false;
    } catch (_) {
      stale = true;
    }
    notifyListeners();
    return !stale;
  }

  /// Sends one change and reads the state again. It throws what the node
  /// answered when it refused, with nothing shown as changed.
  Future<void> _change(Future<void> Function() change) async {
    await change();
    await refresh();
  }

  Future<CommunitySubscription> subscribe(String code) async {
    final sub = await _node.subscribe(code);
    await refresh();
    return sub;
  }

  Future<void> pause(String id) => _change(() => _node.pause(id));
  Future<void> resume(String id) => _change(() => _node.resume(id));
  Future<void> unsubscribe(String id) => _change(() => _node.unsubscribe(id));
  Future<void> addContact(String id, String code) =>
      _change(() => _node.addContact(id, code));
  Future<void> setLimit(String id, int? megabytes) =>
      _change(() => _node.setLimit(id, megabytes));
  Future<void> setBudget(int megabytes) =>
      _change(() => _node.setBudget(megabytes));
}

/// Why nothing can be sent now.
const cantReachNode = "Your phone can't reach your node right now.";

/// The words over a state that isn't current.
String lastReadWords(Communities c) {
  final at = c.readAt;
  return at == null
      ? cantReachNode
      : '$cantReachNode This is what it last read, '
            '${formatAgo(at, now: c.now)}.';
}

String stateWord(SubscriptionState state) => switch (state) {
  SubscriptionState.checking => 'Checking',
  SubscriptionState.active => 'Active',
  SubscriptionState.paused => 'Paused',
};

String? catchUpWords(CatchUp? catchUp) => switch (catchUp) {
  null => null,
  CatchUp.synchronizing => 'Catching up',
  CatchUp.unavailable => 'Nobody answered just now; still trying',
  CatchUp.outOfDate => 'Out of date: it needs more room',
};

/// `1.2 GB in 340 files`.
String heldWords(CommunitySubscription s) =>
    '${formatBytes(s.heldBytes)} in ${s.files} ${s.files == 1 ? 'file' : 'files'}';

/// `38 MB of posts and records`.
String recordsWords(CommunitySubscription s) =>
    '${formatBytes(s.recordsBytes)} of posts and records';

/// `2.5 GB share`, or `limited to 1.0 GB`.
String shareWords(CommunitySubscription s) {
  final limit = s.limitMb;
  return limit == null
      ? '${formatBytes(s.shareBytes)} share'
      : 'limited to ${formatBytes(limit * _mb)}';
}

/// `Subscribed 3 weeks ago`.
String sinceWords(CommunitySubscription s, DateTime now) {
  final days = now
      .difference(DateTime.fromMillisecondsSinceEpoch(s.sinceMs))
      .inDays;
  if (days < 1) return 'Subscribed today';
  if (days == 1) return 'Subscribed yesterday';
  if (days < 14) return 'Subscribed $days days ago';
  if (days < 61) return 'Subscribed ${days ~/ 7} weeks ago';
  return 'Subscribed ${days ~/ 30} months ago';
}

/// What the app says for a condition (Doc 44, R2).
String conditionWords(CommunityCondition c) => switch (c) {
  CommunityCondition.recordsNeedRoom =>
    'Paused: its posts and records need more room than its share',
  CommunityCondition.outOfDate =>
    'Out of date: it needs more room to stay up to date',
  CommunityCondition.wantsRoom => 'Wants more room than its share',
  CommunityCondition.recentHistoryOnly =>
    'Keeps only recent membership history',
  CommunityCondition.ownPostNoRoom =>
    "No room for your post here: this community's share holds only your "
        "own posts and records it can't do without",
  CommunityCondition.diskNearlyFull =>
    "Your node's disk is nearly full: community copies were let go, and "
        "nothing is fetched until there's space",
  // Stage 5.7 writes these two; until then one plain line serves both.
  CommunityCondition.earlierLeavingUnsettled ||
  CommunityCondition.membershipRecordsNotBack =>
    "Your membership here isn't settled on this node yet",
};

/// What she can do about it.
String conditionRemedy(CommunityCondition c) => switch (c) {
  CommunityCondition.recordsNeedRoom || CommunityCondition.outOfDate =>
    'Raise the budget, raise its limit, or unsubscribe from something.',
  CommunityCondition.wantsRoom =>
    'Raise the budget, raise its limit, or unsubscribe from something. Or '
        'leave it: your node carries on with what fits.',
  CommunityCondition.recentHistoryOnly ||
  CommunityCondition.ownPostNoRoom => 'Raise the budget.',
  CommunityCondition.diskNearlyFull => 'Free space on your node.',
  CommunityCondition.earlierLeavingUnsettled ||
  CommunityCondition.membershipRecordsNotBack => 'Nothing to do but wait.',
};

/// The row under You → Home node: `Communities: 3.1 of 10 GB`.
String budgetRowWords(CommunityBudget b) =>
    'Communities: ${_gb(b.countedBytes)} of ${_gb(b.budgetBytes)} GB';

/// A figure in gigabytes without its unit, as `3.1` or `10`.
String _gb(int bytes) {
  final gb = bytes / (1024 * 1024 * 1024);
  return gb >= 10 || gb == gb.roundToDouble()
      ? gb.round().toString()
      : gb.toStringAsFixed(1);
}

/// What pausing does, said before she confirms.
const pauseWords =
    'Your node stops fetching and sending for this community, and keeps '
    'what it holds.';

/// What unsubscribing does, said before she confirms.
const unsubscribeWords =
    'Your node stops at once. The copies it held for this community go, '
    'unless another community or your own posts keep them. Your own '
    "posts' files stay.";

/// Added for a recognized member.
const leavingIsPublicWords =
    "You're a member here, so leaving is public: your node signs a "
    "withdrawal other members' nodes will see. Rejoining takes at least "
    '24 hours.';

/// What lowering the budget does, said before she confirms.
const loweringWords =
    'Your node lets go at once of copies over the new budget, the ones '
    'used least lately first. Posts and records are kept before copies. '
    "Your own posts' files are never touched.";
