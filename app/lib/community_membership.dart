/// Her membership of a community in plain words (P12 stage 5.7, ADR 0048
/// §5.7): where she stands and why, what brings it back, and what she's
/// offered. The node works it all out. There's no score, count or progress
/// in it: the node sends none, and nothing here says how far along she is.
library;

import 'package:flutter/foundation.dart';

import 'format.dart';

/// Whether she's a recognized member now, and if not, why not, by the
/// records her node holds.
enum MembershipStanding {
  member,

  /// It ran out. It comes back by itself once her node has helped other
  /// members again.
  lapsed,

  /// She left, publicly, and has subscribed again.
  withdrawn,

  /// Under the community's discipline.
  restricted,

  /// Her node is still reading or checking the records that would say.
  pending,

  /// She has never been one.
  never,

  /// Something a newer node says, which this app can't.
  unknown,
}

/// What a member is, each with what those before it may do.
enum MemberRole {
  reader('Reader'),
  writer('Writer'),
  moderator('Moderator'),
  founder('Founder');

  const MemberRole(this.word);

  final String word;
}

/// Her membership of one community, as her node last said.
@immutable
class CommunityMembership {
  const CommunityMembership({
    required this.standing,
    this.since,
    this.again,
    this.role,
    this.vouching = true,
    this.offers = const [],
  });

  final MembershipStanding standing;

  /// When it lapsed, or when she left. Null for a lapse whose date her node
  /// no longer has: it lets go of old vouches, and the date goes with them.
  final DateTime? since;

  /// When she's a member again after leaving. Null if she won't be one
  /// then, by what her node holds now.
  final DateTime? again;

  /// What she is as a member: now, or once her membership is back.
  final MemberRole? role;

  /// Her node vouches for members whose nodes help it.
  final bool vouching;

  /// The offers to be a Writer she can accept now.
  final List<WriterOffer> offers;

  bool get isMember => standing == MembershipStanding.member;

  /// She's a Writer, or is one again when her membership comes back, so
  /// that she can give it up.
  bool get isWriter =>
      role == MemberRole.writer &&
      (isMember || standing == MembershipStanding.lapsed);

  /// She sees who might be a Writer: those members suggested, and those
  /// whose nodes helped hers.
  bool get seesSuggested =>
      isMember && (role == MemberRole.moderator || role == MemberRole.founder);
}

/// A moderator's offer to her to be a Writer.
@immutable
class WriterOffer {
  const WriterOffer({
    required this.recognition,
    required this.openUntil,
    this.moderatorName,
  });

  /// Names the offer, to accept it.
  final String recognition;

  /// The last moment she can accept it.
  final DateTime openUntil;

  /// The name the moderator gives themselves. Null when her node has none.
  final String? moderatorName;
}

/// Someone a moderator might make a Writer.
@immutable
class WriterSuggestion {
  const WriterSuggestion({
    required this.identity,
    this.name,
    this.nominators = 0,
    this.servedHere = false,
    this.offeredUntil,
  });

  final String identity;

  /// The name they give themselves. Null when her node has none.
  final String? name;

  /// Members who suggested them. It's said whether that's one or more, and
  /// never how many: it's no tally of votes.
  final int nominators;

  /// Their node helped hers in the last 30 days.
  final bool servedHere;

  /// Until when an offer made to them is open.
  final DateTime? offeredUntil;
}

/// Where her leaving of a community stands.
enum LeavingState {
  /// Still going out to other members' nodes, until 3 have confirmed it.
  delivering,

  /// 30 days passed without 3 nodes confirming it.
  gaveUp,

  /// A membership record signed on another of her devices hasn't reached
  /// this node, so whether leaving had to be public isn't known.
  unsettled,

  /// Something a newer node says, which this app can't.
  unknown,
}

/// A community she left whose other members may not all know yet.
@immutable
class CommunityLeaving {
  const CommunityLeaving({
    required this.id,
    required this.name,
    required this.state,
    this.confirmed = 0,
  });

  final String id;
  final String name;
  final LeavingState state;

  /// How many other nodes have confirmed it. The rest get it from those, so
  /// with one it has reached the community.
  final int confirmed;
}

/// Her membership in one line, for the list. Null when only the community's
/// page can say it, as when it can't be checked because the community is
/// [paused].
String? membershipLine(
  CommunityMembership m, {
  required bool paused,
  required DateTime now,
}) => switch (m.standing) {
  MembershipStanding.member => "You're a ${_role(m)}",
  MembershipStanding.lapsed => 'Your membership lapsed',
  MembershipStanding.withdrawn when m.again != null =>
    "You'll be a member again ${_again(m.again!, now)}",
  MembershipStanding.withdrawn => "You left, and aren't a member now",
  MembershipStanding.restricted => 'Your membership is restricted',
  MembershipStanding.pending when paused => null,
  MembershipStanding.pending => 'Checking your membership…',
  MembershipStanding.never => 'Not a member yet',
  MembershipStanding.unknown => null,
};

/// Where she stands in [community] and what changes it, for its page. While
/// it's [paused] her node helps nobody there, so nothing of it renews or
/// comes back.
String membershipWords(
  CommunityMembership m, {
  required String community,
  required bool paused,
  required DateTime now,
}) {
  String day(DateTime? at) =>
      at == null ? '' : ' on ${formatDay(at, now: now)}';
  return switch (m.standing) {
    MembershipStanding.member when paused =>
      "You're a ${_role(m)} in $community. Your membership doesn't renew "
          'while the community is paused.',
    MembershipStanding.member =>
      "You're a ${_role(m)} in $community. Your membership renews on its own "
          'while your node keeps helping.',
    MembershipStanding.lapsed => [
      m.since == null
          ? 'Your membership lapsed, and your node no longer has the date.'
          : 'Your membership lapsed${day(m.since)}.',
      if (paused)
        'It can come back once you resume the community, when your node has '
            'helped other members again.'
      else
        'It comes back on its own when your node has helped other members '
            'again.',
      ?_withIt(m.role),
    ].join(' '),
    MembershipStanding.withdrawn when m.again != null =>
      'You left${day(m.since)}, and coming back takes at least 24 hours. '
          "You'll be a member again ${_again(m.again!, now)}.",
    MembershipStanding.withdrawn when paused =>
      "You left${day(m.since)}, so you're not a member now. You can be one "
          'again once you resume the community.',
    MembershipStanding.withdrawn =>
      "You left${day(m.since)}, so you're not a member now. Your membership "
          'comes back on its own when your node has helped other members '
          'again.',
    MembershipStanding.restricted =>
      "Your membership in $community is restricted, so you can't act as a "
          "member there now. You're still subscribed.",
    MembershipStanding.pending when paused =>
      "Your membership can't be checked while the community is paused.",
    MembershipStanding.pending => 'Checking your membership…',
    MembershipStanding.never when paused =>
      "You're not a member of $community yet. You can become one once you "
          'resume it, when your node has helped other members.',
    MembershipStanding.never =>
      "You're not a member of $community yet. Membership comes on its own, "
          "when your node has helped other members and they've vouched for "
          'you.',
    MembershipStanding.unknown =>
      'Your node says something of your membership that this version of the '
          "app can't show. Update the app to see it.",
  };
}

String _role(CommunityMembership m) => (m.role ?? MemberRole.reader).word;

/// `from 09:00 tomorrow`. Her node sees to it a few minutes after that.
String _again(DateTime again, DateTime now) => again.isAfter(now)
    ? 'from ${formatWhen(again, now: now)}'
    : 'in a few minutes';

/// What comes back with a membership that lapsed, besides being a Reader.
String? _withIt(MemberRole? role) => switch (role) {
  null || MemberRole.reader => null,
  MemberRole.writer => "You'll be a Writer again when it does.",
  MemberRole.moderator || MemberRole.founder =>
    "You're still a ${role.word}, and can act as one again when it does.",
};

/// What membership is and what keeps it, for whoever wants to know. Each
/// line is something the nodes do (ADR 0048 §5.1–5.3).
const membershipExplained = [
  "It comes from what your node does, not from what you post. When it's "
      "passed on posts and files that another member's node was missing, on "
      "several days, that member's node vouches for you. Once two members' "
      "nodes do, you're a member yourself: a Reader.",
  'A vouch lasts 30 days. Nodes renew theirs by themselves while yours keeps '
      "helping, so there's nothing for you to do, and no need to open the "
      'app. If your node stops for long, your membership lapses until it has '
      'helped again.',
  'Vouches are public: members can see who vouched for whom. What your node '
      'received, and from whom, stays on your node.',
];

/// The vouching switch, and what it does (ADR 0048 §5.7).
const vouchingTitle = 'Vouch for members whose nodes help yours';

String vouchingWords(CommunityMembership m) => [
  'Your vouches are public; what your node received stays private.',
  if (!m.vouching) "Off: your node's earlier vouches count until they run out.",
  if (m.vouching &&
      const {
        MembershipStanding.lapsed,
        MembershipStanding.withdrawn,
        MembershipStanding.never,
      }.contains(m.standing))
    "Your node vouches while you're a member.",
].join(' ');

/// `Bob recognized you as a Writer in Gardeners. Accept?`
String offerWords(String? moderator, String community) =>
    '${_moderator(moderator)} recognized you as a Writer in $community. '
    'Accept?';

String _moderator(String? name) =>
    name == null || name.isEmpty ? 'A moderator' : name;

/// What a Writer is, said wherever someone is made one.
const writerWords =
    "A Writer can start threads there, and can sponsor one by someone who "
    "isn't a Writer yet. A sponsor's name stands with the thread.";

/// What accepting [offer] does, said before she does.
String offerDoesWords(
  WriterOffer offer,
  CommunityMembership m, {
  required DateTime now,
}) => [
  'Accepting is public, and you can stop being a Writer at any time.',
  if (!m.isMember) 'It counts once your membership is back.',
  'The offer is open until ${formatWhen(offer.openUntil, now: now)}. If you '
      "don't want it, leave it: it runs out by itself.",
].join(' ');

/// Said in place of *Accept* while the community is paused.
const offerPausedWords = 'To accept, resume the community first.';

/// For the list, where the offer itself isn't.
const offerWaitsWords = 'An offer to be a Writer is waiting for you';

/// What giving up being a Writer does, said before she confirms.
const stopWritingWords = [
  "You'll be a Reader: you can't start threads there, or sponsor one for "
      'someone else.',
  "It's public. To be a Writer again you need a new offer from a moderator.",
];

/// Added when leaving is public and she's more than a Reader. Once her
/// membership lapsed she isn't a Writer, and would be one again with it; an
/// office she still holds.
String? leavingEndsRoleWords(CommunityMembership? m) => switch (m?.role) {
  null || MemberRole.reader => null,
  MemberRole.writer when !m!.isMember =>
    "You won't be a Writer again either: if you rejoin, it's as a Reader.",
  final role =>
    "It also ends your being a ${role.word}: if you rejoin, it's as a "
        'Reader.',
};

/// What suggesting somebody as a Writer does, said before she does (Doc 46,
/// R3).
List<String> suggestingWords(String community) => [
  "It tells $community's moderators that you think they should be a Writer. "
      '$writerWords',
  "It's signed with your ID, and others there can see it. It counts for 30 "
      'days, and makes nobody a Writer by itself: a moderator decides.',
];

const suggestedNowWords = 'Suggested. A moderator decides.';

/// Over the list a moderator sees of who might be a Writer.
const suggestedWords =
    'Readers whom members suggested, and Readers whose nodes helped yours. '
    "It's for you to look at: being listed makes nobody a Writer, and nobody "
    'else sees your list.';

const nobodySuggestedWords = 'Nobody is suggested right now.';

/// Why [s] is on the list, and what's been done about it.
String suggestionWords(WriterSuggestion s, {required DateTime now}) => [
  if (s.nominators == 1) 'A member suggested them',
  if (s.nominators > 1) 'More than one member suggested them',
  if (s.servedHere) 'Their node helped yours',
  if (s.offeredUntil case final until?)
    'Offered: they can accept until ${formatWhen(until, now: now)}',
].join('\n');

/// Someone as a moderator's list names them. One without a name is told
/// apart by the start of their identity.
String suggestedName(WriterSuggestion s) => switch (s.name) {
  null || '' =>
    'No name (${s.identity.length > 10 ? s.identity.substring(0, 10) : s.identity})',
  final name => name,
};

/// Asks a moderator before they make someone's offer.
String recognizeTitle(WriterSuggestion s) => switch (s.name) {
  null || '' => 'Recognize this Reader as a Writer?',
  final name => 'Recognize $name as a Writer?',
};

/// What recognizing someone does, said before she confirms.
const recognizeWords = [
  'It makes them an offer, which they can accept within 14 days. '
      '$writerWords',
  "It's public, and you can't take it back.",
];

/// How her leaving of a community stands. Her node asks for 3 confirmations,
/// and a small community may not have 3 other nodes: with 1 or 2 it isn't
/// called undelivered (the maintainer, 2026-12-24).
String leavingWords(CommunityLeaving left) => switch (left.state) {
  LeavingState.delivering when left.confirmed == 0 =>
    'No other node has confirmed your leaving yet. Your node goes on '
        'sending it.',
  LeavingState.delivering =>
    'Your leaving has reached the community. Your node goes on sending it '
        'until 3 nodes have confirmed it, for 30 days at most.',
  LeavingState.gaveUp when left.confirmed == 0 =>
    "Your leaving couldn't be delivered: no other node confirmed it in 30 "
        "days. It'll go out if you subscribe again.",
  LeavingState.gaveUp =>
    'Your leaving reached the community, though fewer than 3 nodes '
        "confirmed it in 30 days. There's nothing you need to do.",
  LeavingState.unsettled =>
    "Your leaving isn't settled: a membership record signed on another of "
        "your devices hasn't reached this node. If you subscribe again, it's "
        'settled once that record is here.',
  LeavingState.unknown =>
    'Your node says something of your leaving that this version of the app '
        "can't show. Update the app to see it.",
};
