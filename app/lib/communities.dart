/// Communities as the phone knows them (P12 stage 4.7, Doc 44): the owner's
/// subscriptions, her membership in each (stage 5.7, whose words are in
/// `community_membership.dart`) and her one budget for them. The node does
/// all the work; the phone shows what the node last said and carries her
/// decisions.
///
/// Nothing here talks to the node itself. [CommunityNode] is what the
/// screens need from it (Doc 44, R4); `community_bridge.dart` provides it
/// over the bridge, and the tests provide fixed answers.
library;

import 'package:flutter/foundation.dart';

import 'community_membership.dart';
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
  /// this node.
  earlierLeavingUnsettled,

  /// Her own membership records aren't all back on this node.
  membershipRecordsNotBack,

  /// Its node is asking for the community again after a pause for room, and
  /// nobody it knows is left to ask. Only a contact she adds can bring it
  /// back.
  noNodeToAsk,

  /// Its node has no node to pull the community from, so nothing of it
  /// arrives. It goes on trying the ones it knows (ADR 0047, amended
  /// 2026-12-22, part 5).
  noNodeToPullFrom,

  /// It arrives, from 1 node, and her node has found no other for 2 hours
  /// or more. For her to know, and nothing she has to act on: her node goes
  /// on looking, and in a community of two nodes there is no other.
  oneNodeToPullFrom;

  /// Nothing of the community arrives. The others are for her to know while
  /// it does.
  bool get notReceiving => this == noNodeToAsk || this == noNodeToPullFrom;
}

/// What a node asked for a community did, as her own node saw it (ADR 0047,
/// amended 2026-12-22, part 3).
enum ContactAnswer {
  notAsked,

  /// None in the asks made so far. It's asked again, a few times at most.
  noAnswer,

  /// It said it was busy. It's asked again the same way.
  busy,

  /// It answered, and isn't serving this community. It isn't asked again.
  notServing,

  /// It sent a founding record that failed its checks. It isn't asked
  /// again.
  badRecord,

  /// It sent the founding record, so she's subscribed.
  served,
}

/// How the check of a new subscription ended.
enum CheckEnd {
  /// A node sent the founding record: she's subscribed.
  subscribed,

  /// Its 10 minutes passed. Nothing is kept on her node.
  timedOut,

  /// She cancelled it. Nothing is kept on her node.
  cancelled,

  /// The founding record came, and there's no room for it in her budget.
  /// Nothing is kept on her node.
  noRoom,

  /// She isn't subscribed, and her node no longer knows how the check
  /// ended.
  unknown,
}

/// One node a check asks, by its code.
@immutable
class CommunityContact {
  const CommunityContact(this.code, this.answer, {this.asks = 0});

  final String code;
  final ContactAnswer answer;

  /// How often it was asked.
  final int asks;

  /// It said no, so it isn't asked again in this check.
  bool get saidNo =>
      answer == ContactAnswer.notServing || answer == ContactAnswer.badRecord;
}

/// Her node's check of a community's founding record, as it last said.
@immutable
class CommunityCheck {
  const CommunityCheck({
    required this.id,
    this.left,
    this.afterPause = false,
    this.contacts = const [],
    this.asked = 0,
    this.ended,
  });

  /// The community's ID.
  final String id;

  /// The time left when the node answered. Null once it ended, and for one
  /// after a pause for room.
  final Duration? left;

  /// It's of a subscription she had, whose records went with a pause for
  /// room. The node asks the nodes it kept for it, without a time limit. It
  /// can't be cancelled, only left.
  final bool afterPause;

  /// The nodes it asks, in that order. Empty for one after a pause.
  final List<CommunityContact> contacts;

  /// How many nodes it has asked.
  final int asked;

  /// Null while it goes on.
  final CheckEnd? ended;
}

/// Most nodes one check asks in its life, and most contacts a node keeps for
/// one community.
const maxContacts = 8;

/// What a node with no node to pull a community from, or one, saw. It says
/// how many nodes, never which.
@immutable
class ShortOfNodes {
  const ShortOfNodes({required this.lasted, this.tried = 0});

  /// For how long it has had one or none, by the node's own clock.
  final Duration lasted;

  /// Nodes it tried and can't pull from.
  final int tried;
}

/// A community's code, read: whose it is, and the nodes to ask for it.
@immutable
class CommunityCode {
  const CommunityCode(this.id, [this.nodes = const [], this.post, this.reply]);

  final String id;
  final List<String> nodes;

  /// What a link names in it, if that's where the code is from.
  final String? post;
  final String? reply;

  /// As it's written, for the node or for someone else.
  String get text => [id, ...nodes].join(' ');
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
    this.check,
    this.contacts = const [],
    this.shortOfNodes,
    this.membership,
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

  /// Unsubscribing would sign a public withdrawal: she's a recognized member,
  /// or has been one since she last left.
  final bool recognizedMember;

  /// How its check goes, while it's Checking. An older node doesn't say.
  final CommunityCheck? check;

  /// The contacts she gave for it, by their codes, in the order given: the
  /// node turns to them when it has too few others. It keeps [maxContacts]
  /// at most, each until she removes it or unsubscribes. An older node
  /// doesn't say.
  final List<String> contacts;

  /// What her node saw, with [CommunityCondition.noNodeToPullFrom] and
  /// [CommunityCondition.oneNodeToPullFrom].
  final ShortOfNodes? shortOfNodes;

  /// Where she stands there. An older node doesn't say.
  final CommunityMembership? membership;

  /// It's a new subscription still being checked, so there's nothing to
  /// leave yet: it's cancelled, not unsubscribed from.
  bool get isNew =>
      state == SubscriptionState.checking &&
      check != null &&
      !check!.afterPause;

  /// Nobody is left to ask for it.
  bool get noNodeToAsk => conditions.contains(CommunityCondition.noNodeToAsk);

  /// Nothing of it arrives, for want of a node to pull it from.
  bool get notReceiving => conditions.any((c) => c.notReceiving);

  /// Why it shows nothing yet, as said beside its state. Of one that isn't
  /// received the notice says how it is, and a paused one doesn't catch up
  /// until it's resumed.
  CatchUp? get catchUpShown =>
      notReceiving ||
          state == SubscriptionState.paused && catchUp != CatchUp.outOfDate
      ? null
      : catchUp;

  /// It arrives from 1 node.
  bool get fromOneNode =>
      conditions.contains(CommunityCondition.oneNodeToPullFrom);
}

/// A community as a screen names it. Until its founding record is on her
/// node, the start of its code stands in for the name.
String communityName(String id, String? name) =>
    name ?? (id.length > 10 ? id.substring(0, 10) : id);

/// Her communities, as the node's one answer gives them.
@immutable
class CommunityList {
  const CommunityList(this.subscriptions, [this.leavings = const []]);

  final List<CommunitySubscription> subscriptions;

  /// Those she left whose other members may not know yet. An older node
  /// doesn't say.
  final List<CommunityLeaving> leavings;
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
  Future<CommunityList> list();

  /// Reads a community's code. Nothing is sent. It throws what's wrong with
  /// it.
  Future<CommunityCode> readCode(String text);

  /// Starts a subscription from a community's code. The answer comes once
  /// each node it names was asked, or after 20 seconds: the subscription as
  /// it is then, which may still be Checking.
  Future<CommunitySubscription> subscribe(String code);

  /// How the check of a community goes, or how its last one ended, which
  /// the node remembers for 10 minutes. Null if it knows of none.
  Future<CommunityCheck?> check(String id);

  /// Cancels the check of a new subscription, and never ends a
  /// subscription. The answer says how the check ended: a node may have
  /// sent the community first.
  Future<CommunityCheck?> cancelCheck(String id);

  Future<void> pause(String id);
  Future<void> resume(String id);
  Future<void> unsubscribe(String id);

  /// A node to reach this community through, by its code. The node tries it,
  /// and keeps it unless it has [maxContacts] already.
  Future<void> addContact(String id, String code);

  /// Takes a node off the contacts kept for this community. One it's pulled
  /// from stays in use, and one her node worked with may be tried again.
  Future<void> removeContact(String id, String code);

  /// Her cap on one community, in megabytes. Null: none.
  Future<void> setLimit(String id, int? megabytes);

  /// Whether her node vouches for members whose nodes help it. An older
  /// node refuses it, as it does the rest about membership.
  Future<void> setVouching(String id, bool on);

  /// Accepts an offer to be a Writer, by its [WriterOffer.recognition].
  Future<void> acceptWriter(String id, String recognition);

  /// Gives up being a Writer.
  Future<void> resignWriter(String id);

  /// For a moderator: who might be a Writer.
  Future<List<WriterSuggestion>> writerSuggestions(String id);

  /// Offers someone, by their identity, to be a Writer.
  Future<void> recognizeWriter(String id, String identity);

  Future<CommunityBudget> budget();

  /// Applied at once on the node, and saved there.
  Future<void> setBudget(int megabytes);
}

/// What the phone last read of her communities, and whether it can act now.
class Communities extends ChangeNotifier {
  Communities(this._node, {required this.online, DateTime Function()? now})
    : _now = now ?? DateTime.now,
      _wasOnline = online();

  final CommunityNode _node;

  /// Whether the app reaches the node, as the rest of the app knows it.
  final bool Function() online;
  final DateTime Function() _now;

  /// Null until the node answered once.
  List<CommunitySubscription>? subscriptions;

  /// The communities she left that her node isn't done with.
  List<CommunityLeaving> leavings = const [];
  CommunityBudget? budget;

  /// When the node last answered.
  DateTime? readAt;

  /// The last read failed: what's shown is the last state read, and it's
  /// marked as that.
  bool stale = false;

  /// The check of each new subscription as last read, open or ended, and
  /// when an open one ends by the phone's clock.
  final _checks = <String, CommunityCheck>{};
  final _ends = <String, DateTime>{};

  /// When the phone read that a check had ended in a subscription.
  final _served = <String, DateTime>{};

  /// New subscriptions she asked for here. A node may serve one before the
  /// phone reads its check, so the node is asked how that went.
  final _begun = <String>{};

  /// The reads sent, and the latest of them the node answered.
  int _reads = 0;
  int _taken = 0;

  /// How many reads are under way.
  int _underWay = 0;

  /// Whether the app reached the node when the screens were last told.
  bool _wasOnline;

  /// Whether the phone reaches the node now, as far as it knows. Subscribing
  /// and unsubscribing are only offered then (Doc 44, R5).
  bool get reachable => online() && !stale;

  /// What's shown is only what the phone last read, and is marked as that.
  bool get old => !reachable && (stale || readAt != null);

  /// A read is under way, so a screen that keeps itself current waits.
  bool get reading => _underWay > 0;

  /// The latest read the node answered, for a screen that reads something
  /// more each time.
  int get lastRead => _taken;

  /// The app's own view of the node may have changed: what's shown is
  /// marked, or no longer, at once.
  void reachabilityChanged() {
    final now = online();
    if (now == _wasOnline) return;
    _wasOnline = now;
    notifyListeners();
  }

  DateTime get now => _now();

  CommunitySubscription? find(String id) {
    for (final s in subscriptions ?? const <CommunitySubscription>[]) {
      if (s.id == id) return s;
    }
    return null;
  }

  /// The check of a new subscription to [id], as last read: how it goes,
  /// or how it ended. Null if the phone read of none.
  CommunityCheck? checkOf(String id) => _checks[id];

  /// What each node did in the check that subscribed her to [id], for as
  /// long as her node remembers it too. Null if there's nothing to tell.
  CommunityCheck? servedCheck(String id) {
    final at = _served[id];
    final check = _checks[id];
    if (at == null || check == null || check.contacts.isEmpty) return null;
    return now.difference(at) < _remembered ? check : null;
  }

  /// How long a node remembers a check that ended.
  static const _remembered = Duration(minutes: 10);

  /// The time a new subscription's check has left now. Null if it has none.
  Duration? timeLeft(String id) {
    final ends = _ends[id];
    if (ends == null) return null;
    final left = ends.difference(now);
    return left.isNegative ? Duration.zero : left;
  }

  /// A new subscription is being checked, so a screen that shows it reads
  /// it again every few seconds.
  bool get checking =>
      _checks.values.any((c) => c.ended == null) ||
      (subscriptions?.any((s) => s.isNew) ?? false);

  void _noteCheck(CommunityCheck check) {
    if (check.afterPause) return;
    _checks[check.id] = check;
    if (check.ended == null) {
      _served.remove(check.id);
    } else {
      _begun.remove(check.id);
      if (check.ended == CheckEnd.subscribed) {
        _served.putIfAbsent(check.id, () => now);
      }
    }
    final left = check.left;
    if (left == null) {
      _ends.remove(check.id);
    } else {
      _ends[check.id] = now.add(left);
    }
  }

  void _forgetCheck(String id) {
    _checks.remove(id);
    _ends.remove(id);
    _served.remove(id);
    _begun.remove(id);
  }

  /// Reads the list and the budget again. True if the node answered.
  Future<bool> refresh() async {
    final read = ++_reads;
    _underWay++;
    try {
      final list = await _node.list();
      final subs = list.subscriptions;
      final b = await _node.budget();
      // Two reads can be under way, and the later answered first.
      if (read < _taken) return !stale;
      _taken = read;
      subscriptions = subs;
      leavings = list.leavings;
      budget = b;
      readAt = now;
      stale = false;
      await _readChecks(subs, read);
    } catch (_) {
      // Nor does one that failed count once a later one was answered.
      if (read < _taken) return !stale;
      stale = true;
    } finally {
      _underWay--;
    }
    notifyListeners();
    return !stale;
  }

  /// Takes the checks the list tells of. One that went on and isn't in it
  /// any more has ended: the node is asked how. If it doesn't remember, as
  /// after it was started again, what the phone last read stands.
  Future<void> _readChecks(List<CommunitySubscription> subs, int read) async {
    for (final s in subs) {
      if (s.isNew) {
        _noteCheck(s.check!);
      } else if (s.state != SubscriptionState.checking) {
        await _readServed(s.id, read);
      } else if (!_begun.contains(s.id)) {
        // Checked again after a pause for room, or by a node that doesn't
        // tell of its checks.
        _forgetCheck(s.id);
      }
    }
    final over = [
      for (final check in _checks.values)
        if (check.ended == null && !subs.any((s) => s.id == check.id)) check,
    ];
    for (final was in over) {
      final check = await _node.check(was.id);
      if (read < _taken) return;
      _noteCheck(
        check ??
            CommunityCheck(
              id: was.id,
              contacts: was.contacts,
              asked: was.asked,
              ended: CheckEnd.unknown,
            ),
      );
    }
  }

  /// She's subscribed to [id]. If that came of a check the phone read of or
  /// asked for, the node is asked once what each node in it did.
  Future<void> _readServed(String id, int read) async {
    final was = _checks[id];
    if (was?.ended == CheckEnd.subscribed) return;
    final open = was != null && was.ended == null;
    if (!open && !_begun.contains(id)) return _forgetCheck(id);
    CommunityCheck? check;
    try {
      check = await _node.check(id);
    } catch (_) {
      // A node that told of the check can tell how it ended, so it didn't
      // answer. One from before checks were told of refuses, and that says
      // nothing of what else was read.
      if (open) rethrow;
    }
    if (read < _taken) return;
    if (check?.ended == CheckEnd.subscribed) {
      _noteCheck(check!);
    } else {
      _forgetCheck(id);
    }
  }

  /// Sends one change and reads the state again. It throws what the node
  /// answered when it refused, with nothing shown as changed. The phone may
  /// have lost the node while she read a dialog: then nothing is sent.
  Future<void> _change(Future<void> Function() change) async {
    if (!reachable) throw const NodeOutOfReach();
    await change();
    await refresh();
  }

  /// Reads a community's code, as someone gave it to her. It throws what's
  /// wrong with it.
  Future<CommunityCode> readCode(String text) => _node.readCode(text);

  /// Subscribes through the nodes [code] names. While the node is asked,
  /// [refresh] shows the check it began.
  Future<CommunitySubscription> subscribe(CommunityCode code) async {
    _forgetCheck(code.id);
    // Not for one she has already, paused say: nothing is checked for it.
    if (find(code.id) == null) _begun.add(code.id);
    final sub = await _node.subscribe(code.text);
    if (!await refresh()) {
      // It answered this, if not the question after it.
      _putAside(sub.id);
      subscriptions = [...?subscriptions, sub];
      if (sub.isNew) _noteCheck(sub.check!);
      notifyListeners();
    }
    return sub;
  }

  /// Takes a subscription out of the list as last read.
  void _putAside(String id) => subscriptions = [
    for (final s in subscriptions ?? const <CommunitySubscription>[])
      if (s.id != id) s,
  ];

  /// Cancels the check of a new subscription, and only that. The answer is
  /// how the check ended. [CheckEnd.subscribed]: a node had sent the
  /// community first, so she's subscribed and stays so. Leaving is
  /// [unsubscribe], which a screen asks her to confirm.
  Future<CheckEnd?> cancelCheck(String id) async {
    final check = await _node.cancelCheck(id);
    final end = check?.ended;
    if (end != null) {
      // The node said so, whether or not it answers the next question.
      _noteCheck(check!);
      if (end != CheckEnd.subscribed) _putAside(id);
    }
    await refresh();
    return end;
  }

  Future<void> pause(String id) => _change(() => _node.pause(id));
  Future<void> resume(String id) => _change(() => _node.resume(id));
  Future<void> unsubscribe(String id) => _change(() async {
    await _node.unsubscribe(id);
    _forgetCheck(id);
  });

  /// Adds nodes to reach a community through, by their codes. While it's
  /// being checked they're asked next.
  Future<void> addContacts(String id, List<String> nodes) => _change(() async {
    for (final node in nodes) {
      await _node.addContact(id, node);
    }
  });
  Future<void> removeContact(String id, String node) =>
      _change(() => _node.removeContact(id, node));
  Future<void> setLimit(String id, int? megabytes) =>
      _change(() => _node.setLimit(id, megabytes));
  Future<void> setVouching(String id, bool on) =>
      _change(() => _node.setVouching(id, on));
  Future<void> acceptWriter(String id, WriterOffer offer) =>
      _change(() => _node.acceptWriter(id, offer.recognition));
  Future<void> resignWriter(String id) => _change(() => _node.resignWriter(id));

  /// Who might be a Writer, for a moderator. It throws what the node
  /// answered when it refused.
  Future<List<WriterSuggestion>> writerSuggestions(String id) =>
      _node.writerSuggestions(id);
  Future<void> recognizeWriter(String id, WriterSuggestion s) =>
      _change(() => _node.recognizeWriter(id, s.identity));
  Future<void> setBudget(int megabytes) =>
      _change(() => _node.setBudget(megabytes));
}

/// Why nothing can be sent now.
const cantReachNode = "Your phone can't reach your node right now.";

/// A change wasn't sent, since the phone doesn't reach the node.
class NodeOutOfReach implements Exception {
  const NodeOutOfReach();

  @override
  String toString() => cantReachNode;
}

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

/// The state of one subscription, with why it shows nothing yet, or how
/// long its check still has: `Checking · About 7 minutes left`.
String stateLine(Communities c, CommunitySubscription s) => [
  stateWord(s.state),
  ?(s.isNew ? leftWords(c.timeLeft(s.id)) : null),
  ?catchUpWords(s.catchUpShown),
].join(' · ');

/// `About 7 minutes left`.
String? leftWords(Duration? left) {
  if (left == null) return null;
  if (left.inSeconds < 60) return 'Less than a minute left';
  final minutes = (left.inSeconds / 60).round();
  return minutes == 1 ? 'About a minute left' : 'About $minutes minutes left';
}

/// A node as a screen names it: the start of its code.
String nodeName(String code) =>
    'Node ${code.length > 10 ? code.substring(0, 10) : code}';

String _asked(int times) => switch (times) {
  1 => 'asked once',
  2 => 'asked twice',
  _ => 'asked $times times',
};

/// What a node asked for a community did, in a check that goes on or is
/// [over].
String contactWords(
  CommunityContact c, {
  bool over = false,
}) => switch (c.answer) {
  ContactAnswer.notAsked => over ? 'Not asked' : 'Not asked yet',
  ContactAnswer.noAnswer => 'No answer (${_asked(c.asks)})',
  ContactAnswer.busy => 'Busy (${_asked(c.asks)})',
  ContactAnswer.notServing => "It answered, and isn't serving this community",
  ContactAnswer.badRecord => 'It sent a founding record that failed its checks',
  ContactAnswer.served => 'It sent the founding record',
};

/// Who sent her a community: `Subscribed through Node 1a2b3c4d5e`.
String servedWords(CommunityCheck check) {
  for (final c in check.contacts) {
    if (c.answer == ContactAnswer.served) {
      return 'Subscribed through ${nodeName(c.code)}';
    }
  }
  return 'The nodes asked';
}

/// How a check ended, for a community she isn't subscribed to.
String endWords(CheckEnd end) => switch (end) {
  CheckEnd.subscribed =>
    "Your node subscribed you to this community, and you've left it since.",
  CheckEnd.timedOut =>
    'Not subscribed: 10 minutes passed, and no node sent this '
        "community's founding record. Nothing was kept on your node.",
  CheckEnd.cancelled =>
    "Cancelled. You're not subscribed, and nothing was kept on your node.",
  CheckEnd.noRoom =>
    "Not subscribed: this community's founding record came, and there's no "
        'room for it in your community budget. Nothing was kept on your '
        'node.',
  CheckEnd.unknown =>
    "Not subscribed: your node couldn't check this community. Your phone "
        "didn't hear why. This is what it last read.",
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
  // Dates on the phone's calendar, not periods of 24 hours: the next morning
  // it was yesterday. Counted in UTC, where no day has 23 or 25 hours.
  DateTime date(DateTime t) => DateTime.utc(t.year, t.month, t.day);
  final since = DateTime.fromMillisecondsSinceEpoch(s.sinceMs);
  final days = date(now.toLocal()).difference(date(since)).inDays;
  if (days < 1) return 'Subscribed today';
  if (days == 1) return 'Subscribed yesterday';
  if (days < 14) return 'Subscribed $days days ago';
  if (days < 61) return 'Subscribed ${days ~/ 7} weeks ago';
  return 'Subscribed ${days ~/ 30} months ago';
}

/// What the app says for a condition of [s] (Doc 44, R2).
String conditionWords(CommunityCondition c, CommunitySubscription s) =>
    switch (c) {
      CommunityCondition.recordsNeedRoom =>
        'Paused: its posts and records need more room than its share. It '
            "resumes by itself when there's room.",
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
      CommunityCondition.earlierLeavingUnsettled =>
        "Your earlier leaving isn't settled: a membership record signed on "
            "another of your devices hasn't reached this node",
      CommunityCondition.membershipRecordsNotBack =>
        "Your own membership records aren't all back on this node",
      CommunityCondition.noNodeToAsk => _notReceivingWords(s.check?.asked),
      CommunityCondition.noNodeToPullFrom => _notReceivingWords(
        s.shortOfNodes?.tried,
      ),
      CommunityCondition.oneNodeToPullFrom => [
        'Receiving this community from 1 node only.',
        ?switch (s.shortOfNodes?.lasted) {
          null => null,
          final d => 'Your node has found no other for ${_lastedWords(d)}.',
        },
      ].join(' '),
    };

/// What her node saw when it has no node to pull a community from: how many
/// it [tried], and not which.
String _notReceivingWords(int? tried) => [
  'Not receiving this community. Your node has no node to pull it from.',
  ?switch (tried ?? 0) {
    0 => null,
    1 => "The 1 it tried didn't answer, or isn't serving it.",
    final n => "The $n it tried didn't answer, or aren't serving it.",
  },
].join(' ');

/// `5 hours`, and from two days on `3 days`.
String _lastedWords(Duration lasted) {
  final hours = lasted.inHours;
  if (hours < 2) return '1 hour';
  return hours < 48 ? '$hours hours' : '${hours ~/ 24} days';
}

/// What she can do about it.
String conditionRemedy(CommunityCondition c) => switch (c) {
  CommunityCondition.recordsNeedRoom =>
    'For room sooner, raise the budget, raise its limit, or unsubscribe from '
        'something.',
  CommunityCondition.outOfDate =>
    'Raise the budget, raise its limit, or unsubscribe from something.',
  CommunityCondition.wantsRoom =>
    'Raise the budget, raise its limit, or unsubscribe from something. Or '
        'leave it: your node carries on with what fits.',
  CommunityCondition.recentHistoryOnly ||
  CommunityCondition.ownPostNoRoom => 'Raise the budget.',
  CommunityCondition.diskNearlyFull => 'Free space on your node.',
  CommunityCondition.earlierLeavingUnsettled ||
  CommunityCondition.membershipRecordsNotBack =>
    "Nothing to do but wait. Until then you can't act as a member here, and "
        'your node vouches for nobody.',
  CommunityCondition.noNodeToAsk =>
    'Add a contact: a node that carries this community.',
  CommunityCondition.noNodeToPullFrom =>
    'Add a contact: a node that carries this community. Your node also goes '
        'on trying by itself.',
  CommunityCondition.oneNodeToPullFrom =>
    'Nothing you need to do: your node goes on looking. If you know another '
        'node that carries this community, you can add it as a contact.',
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

/// While a new subscription is checked.
const checkingWords =
    "Checking: your node is reading this community's founding record. That "
    'takes at most 10 minutes.';

/// While one she had is checked again after a pause for room. With nobody
/// left to ask, the notice says the rest.
String checkingAgainWords(CommunitySubscription s) =>
    "Your node let go of this community's records for room"
    "${s.noNodeToAsk ? '' : ', and is asking the nodes it knows for them '
              'again'}.";

/// Added while the phone can't reach the node.
const stillCheckingWords =
    '$cantReachNode Your node goes on checking on its own.';

/// Said when she cancels a check a moment after it subscribed her.
const cancelledTooLateWords =
    'Too late to cancel: a node had just sent this community, so you\'re '
    'subscribed. To leave, use Unsubscribe.';

/// What giving another contact does, said where she gives its code.
String addContactWords(CommunitySubscription s) {
  final tries = s.noNodeToAsk
      ? 'asks it at once'
      : s.state == SubscriptionState.paused
      ? 'tries it once you resume'
      : 'tries it soon';
  final keeps = s.contacts.length < maxContacts
      ? ', and keeps it to turn to again when it has too few others.'
      : ". It has $maxContacts contacts for this community already, so it "
            "doesn't keep another: to keep this one, remove one of those "
            'first.';
  return 'The code of a node that carries this community. Your node '
      '$tries$keeps';
}

/// What removing a contact does, said before she confirms. It isn't a way to
/// keep her node from another: that node may be one hers has worked with.
const removeContactWords =
    'Your node no longer keeps this one as your contact. If the community '
    'comes from it now, it stays in use. And if the two exchanged something '
    'here in the last 90 days, your node may try it again when it has too few '
    'others.';

/// Said with a contact's whole code: elsewhere she sees only its start.
const contactCodeWords = 'To add it again you need its code:';

/// What pausing does, said before she confirms.
const pauseWords =
    'Your node stops fetching and sending for this community, and keeps '
    'what it holds.';

/// What unsubscribing does, said before she confirms.
const unsubscribeWords =
    'Your node stops at once. The copies it held for this community go, '
    'unless another community or your own posts keep them. Your own '
    "posts' files stay.";

/// Added when leaving is public: for a member, and for somebody who has been
/// one since she last left, as when her membership [m] lapsed. That she is one
/// is said only if her node says so: an older one doesn't tell the two apart.
String leavingIsPublicWords(CommunityMembership? m) => m?.isMember ?? false
    ? "You're a member here, so leaving is public: your node signs a "
          "withdrawal other members' nodes will see. Rejoining takes at least "
          '24 hours.'
    : "You've been a member here, so leaving is public: your node signs a "
          "withdrawal members' nodes will see. Rejoining takes at least 24 "
          'hours.';

/// What lowering the budget does, said before she confirms.
const loweringWords =
    'Your node lets go at once of copies over the new budget, the ones '
    'used least lately first. Posts and records are kept before copies. '
    "Your own posts' files are never touched.";
