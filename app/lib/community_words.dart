/// What the screens say of communities' posts and threads (Doc 46, R1 to
/// R3). The node says what's true; the words are here, in one place, so a
/// test can go through all of them.
library;

import 'format.dart';
import 'src/rust/api/osp.dart';

DateTime at(int ms) => DateTime.fromMillisecondsSinceEpoch(ms);

String _counted(int n, String one, String many) => '$n ${n == 1 ? one : many}';

/// "24 replies", or "24+ replies" where there may be more than the node
/// holds. Reactions aren't among them.
String repliesWords(CommunityPostItem p) {
  if (p.replies == 0) return p.mayLack ? 'No replies here' : 'No replies yet';
  if (p.mayLack) return '${p.replies}+ replies';
  return _counted(p.replies, 'reply', 'replies');
}

/// "3 new", since she last looked. Null if there's nothing to say.
String? newWords(CommunityPostItem p) {
  final n = p.newReplies ?? 0;
  return n == 0 ? null : '$n new';
}

/// What stands in for a post that isn't shown. Null if it is.
String? postGoneWords(CommunityPostItem p) => switch (p.notShown) {
  null => null,
  CommunityNotShown.deleted => 'Original post deleted by its author',
  CommunityNotShown.withdrawn =>
    'Original post taken out of ${p.communityName} by its author',
  CommunityNotShown.unconfirmed =>
    "This post isn't confirmed in ${p.communityName} yet",
  CommunityNotShown.blocked => 'Someone you blocked',
  CommunityNotShown.listed => "Hidden by the project's list",
  CommunityNotShown.unknown => 'Update the app to see this',
};

/// What stands in for a reply that isn't shown. Null if it is.
String? replyGoneWords(CommunityReplyItem r) => replyNotShownWords(r.notShown);

String? replyNotShownWords(CommunityNotShown? why) => switch (why) {
  null => null,
  CommunityNotShown.deleted => 'Deleted by its author',
  CommunityNotShown.blocked => 'Someone you blocked',
  CommunityNotShown.listed => "Hidden by the project's list",
  CommunityNotShown.withdrawn ||
  CommunityNotShown.unconfirmed ||
  CommunityNotShown.unknown => 'Update the app to see this',
};

/// A closed thread, in place of the field for a reply.
String closedWords(int ms) =>
    "Closed on ${formatDate(at(ms))}. New replies aren't taken.";

/// How she's shown to those who don't have her profile: the start of her ID,
/// as anyone is whose name hasn't come.
String shortId(String identity) =>
    identity.length <= 10 ? identity : identity.substring(0, 10);

/// Before text is open to her (ADR 0049, 6.2).
const emojiOnlyWords =
    'You can reply with emoji here. Text opens by itself once a '
    "member's node has vouched for yours, and that comes from your node "
    'helping others.';

/// The day's replies are used up.
String dayFullWords(int aDay, int? againMs) =>
    "That's your $aDay replies here for today."
    '${againMs == null ? '' : ' You can write again at '
              '${formatClock(at(againMs))}.'}';

/// What takes the place of the field for a reply, if she can't write one
/// now. Null if she can.
String? noFieldWords(CommunityPostItem post, CommunityMayReply may) {
  if (post.closedMs != null) return closedWords(post.closedMs!);
  if (post.notShown == CommunityNotShown.unconfirmed) {
    return refusedWords(
      CommunityNoReply.noPost,
      community: post.communityName,
      aDay: may.aDay,
    );
  }
  if (!may.active) {
    return refusedWords(
      CommunityNoReply.notActive,
      community: post.communityName,
      aDay: may.aDay,
    );
  }
  return may.left == 0 ? dayFullWords(may.aDay, may.dayEndsMs) : null;
}

/// Why her node didn't take a reply. What she wrote is still in the field.
String refusedWords(
  CommunityNoReply why, {
  required String community,
  required int aDay,
  int? againMs,
}) => switch (why) {
  CommunityNoReply.notActive =>
    'Your subscription to $community is paused. Resume it to reply.',
  CommunityNoReply.noPost =>
    "This post isn't shown in $community now, so it takes no replies.",
  CommunityNoReply.noParent =>
    "The reply you're answering isn't on your node any more.",
  CommunityNoReply.closed => 'This thread is closed.',
  CommunityNoReply.dayFull => dayFullWords(aDay, againMs),
  CommunityNoReply.emojiOnly => emojiOnlyWords,
  CommunityNoReply.length => 'This is too long for a reply.',
  CommunityNoReply.noRoom =>
    'Your node has no room for your own reply here. You can give this '
        'community more.',
  CommunityNoReply.unknown =>
    "Your node didn't take it. A newer app can say why.",
};

/// A reply of hers that no other node has read yet.
const waitingWords = 'Waiting for another node to pick it up.';

/// While her node can't be reached.
const notNowWords =
    "Your node can't be reached now. What you write stays here until you can "
    'send it.';

const deleteReplyWords =
    'Its text goes from every node that hears of it. What people answered '
    'stays.';

const closeThreadWords =
    "New replies aren't taken from now on. What was said stays, and you can "
    'open it again.';

const reopenThreadWords = 'New replies are taken again.';

/// Asked before her first written reply in a community, and from its page
/// (Doc 46, "Whether her profile goes with it").
List<String> showProfileWords(String community, String identity) => [
  'What you write here is public, and signed with your ID, '
      '${shortId(identity)}. If you delete it, its text goes from every node '
      'that hears of it. Copies people made stay.',
  "If you show who you are, this community's nodes also get your profile, "
      'and pass it on among themselves. It holds your name and picture, the '
      'text and links you put on it, and which home node is yours and how to '
      'reach it.',
  'People who know you already, as those who follow you, see your name '
      'either way.',
];

/// Once under her first reaction.
String seenAsWords(String identity) =>
    "People who don't know you see ${shortId(identity)}.";

const stopShowingWords =
    'Your node stops giving your profile out here. Other nodes drop it once '
    'they get something you write after this.';

/// Whether Activity tells of answers to her in a community, on its page.
const tellRepliesTitle = 'Tell me about replies to me here';
String tellRepliesWords({required bool notified}) => notified
    ? 'Reactions too, in Activity and as a notification'
    : 'Reactions too, in Activity';

/// Her profile in a community, on its page.
String profileHereWords(CommunityShowsProfile shows, String identity) =>
    switch (shows) {
      CommunityShowsProfile.notAsked || CommunityShowsProfile.no =>
        "Not shown with what you write. People who don't know you see "
            '${shortId(identity)}.',
      CommunityShowsProfile.yes => 'Shown with what you write',
      CommunityShowsProfile.posted => 'Shown: your post here took it along',
    };

/// What her node has of a thread, one line each. Empty if there's nothing
/// to say, which doesn't mean that the thread is complete.
List<String> readingWords(CommunityThreadReading r) => [
  if (r.missing > 0)
    '${_counted(r.missing, 'reply', 'replies')} went from your node to make '
        'room.',
  if (r.earlier) _earlier(r),
  if (r.membersUncertain)
    'Some replies went from your node to make room, and may be missing.',
  if (r.newcomersUncertain)
    'Some replies and reactions from people new here went from your node to '
        'make room, and may be missing.',
];

String _earlier(CommunityThreadReading r) {
  final since = r.sinceMs == null
      ? ''
      : ' before ${formatDate(at(r.sinceMs!))}';
  return r.found == 0
      ? 'This thread began$since. Earlier replies may not be on your node.'
      : 'This thread began$since. '
            '${_counted(r.found, 'earlier reply', 'earlier replies')} found so '
            'far. There may be more.';
}

/// What a look for more brought.
String lookedWords(CommunityLookedFor l) {
  final missed = l.recovered + l.reading.missing;
  final others = l.replies - l.recovered;
  final said = [
    if (l.recovered > 0 && l.reading.missing == 0)
      missed == 1 ? 'The missing one is back.' : 'All $missed are back.'
    else if (l.recovered > 0)
      'Found ${l.recovered} of the $missed. ${l.reading.missing} still '
          "${l.reading.missing == 1 ? "isn't" : "aren't"} here.",
    if (others > 0)
      'Found ${_counted(others, 'earlier reply', 'earlier replies')}.',
  ];
  if (said.isNotEmpty) return said.join(' ');
  if (l.notKept > 0) {
    return '${l.notKept} were found and not kept: there\'s no room, or they '
        "didn't pass your node's checks.";
  }
  return 'Nothing more was found this time.';
}

/// To the replies above the one a page is about.
String aboveWords(int n, {required bool more}) => more
    ? 'Show the replies above'
    : 'Show ${_counted(n, 'reply', 'replies')} above';

/// "12 more replies", to what's under something.
String moreWords(int n) =>
    n >= 1000 ? 'More replies' : _counted(n, 'more reply', 'more replies');

/// About, line by line (R2).
List<String> keptWords(CommunityAboutView about) => [
  if (about.repliesSinceMs != null)
    'Your node keeps replies since ${formatDate(at(about.repliesSinceMs!))}.',
  if (about.noLongerFits)
    "Your node keeps this community's discussion for others, and it no longer "
        'fits. You can give it more room.',
];

/// Joined with nothing in it, and why.
String nothingJoinedWords({required bool subscribed, required bool reading}) {
  if (!subscribed) {
    return 'A community is people with something in common, who keep their '
        'posts and talk on their own nodes. Subscribe to one with its code, '
        'and its posts show here.';
  }
  return reading
      ? 'Your node is still reading its communities. Their posts show here '
            'as they come.'
      : 'No posts on your node yet.';
}

/// What she can do about a post in a community, in the list she picks from
/// (R4). Somebody can be asked to sponsor one that's [out] already.
String mayPostWords(CommunityMayPost may, {bool out = false}) => switch (may) {
  CommunityMayPost.yes => 'You can post here',
  CommunityMayPost.needsSponsor =>
    out
        ? 'Needs a sponsor. Ask somebody who can post here'
        : 'Needs a sponsor. You can ask for one once your post is out',
  CommunityMayPost.settling =>
    "Checking what you can do here. Your post waits until that's known",
  CommunityMayPost.paused => 'Paused. Resume it to post',
  CommunityMayPost.there => "It's there already, or on its way",
  CommunityMayPost.unknown => 'Update the app to post here',
};

/// She can add it: her post goes there, or waits there for what's missing.
bool canAdd(CommunityMayPost may) =>
    may == CommunityMayPost.yes || may == CommunityMayPost.settling;

/// A post in a community isn't only there.
const alsoOnProfileWords = 'A post in a community is also on your profile.';

/// Read before her first post in a community: what goes along.
const profileGoesWords =
    "Your profile goes with your post to this community's nodes. It holds "
    'your name and picture, the text and links you put on it, and which home '
    'node is yours and how to reach it.';

/// Where her post stands in one community.
String placeWords(PostInCommunity p, {DateTime? now}) {
  final c = p.name;
  final ask = p.ask;
  if (p.sponsoredBy case final who?) {
    return '$who sponsored your post. Post it in $c?';
  }
  // Somebody is being asked.
  final asking = askOpen(p) ? askWords(ask!, c) : null;
  final by = ask?.state == SponsorAskState.sponsored
      ? '${ask!.sponsor} sponsored it'
      : null;
  return switch (p.state) {
    PostInState.notThere => ask == null ? 'Not in $c' : askWords(ask, c),
    PostInState.waiting => switch (p.why) {
      PostWaitsFor.nextRound => 'On its way to $c',
      // With a sponsor still to come, resuming alone doesn't post it.
      PostWaitsFor.paused =>
        asking == null
            ? '$c is paused. Your node posts it there once you resume it.'
            : '$asking $c is paused, and nothing is posted there until you '
                  'resume it.',
      PostWaitsFor.settling =>
        'Your node is checking what you can do in $c. It posts it there if '
            'you may.',
      PostWaitsFor.sponsor => asking ?? 'It needs a sponsor in $c.',
      PostWaitsFor.room =>
        'Your node has no room for your own post in $c. You can give this '
            'community more.',
      PostWaitsFor.anotherNode ||
      PostWaitsFor.unknown ||
      null => 'Waiting for another node of $c. Your node posts it there then.',
    },
    PostInState.unconfirmed => ['In $c, not confirmed yet', ?by].join('. '),
    PostInState.confirmed => ['In $c', ?by].join('. '),
    PostInState.tooFew => [
      "Not confirmed in $c: too few members' nodes saw it in its first day.",
      ?shownUntilWords(p.untilMs, now: now),
    ].join(' '),
    PostInState.takenOut => 'Taken out of $c',
    PostInState.unknown => 'Update the app to see how it stands in $c',
  };
}

/// Until when a post that wasn't confirmed in a community is shown there.
String? shownUntilWords(int? until, {DateTime? now}) => until == null
    ? null
    : at(until).isAfter(now ?? DateTime.now())
    ? "It's shown there until ${formatDate(at(until))}."
    : "It isn't shown there any more.";

/// How a request of hers for a sponsor in [community] stands (R5).
String askWords(SponsorAsk ask, String community) {
  final who = ask.sponsor;
  return switch (ask.state) {
    SponsorAskState.onItsWay =>
      "Asking $who to sponsor it in $community. Their node hasn't answered "
          'yet.',
    SponsorAskState.asked =>
      'Asked $who on ${formatDate(at(ask.askedMs))} to sponsor it in '
          '$community.',
    SponsorAskState.sponsored => '$who sponsored it in $community.',
    SponsorAskState.no => "$who didn't take it on in $community.",
    SponsorAskState.cant => "$who can't sponsor a post in $community.",
    SponsorAskState.oneOpen =>
      '$who had another request of yours in $community then, and takes one at '
          'a time.',
    SponsorAskState.outOfTime =>
      'No answer from $who in 14 days, about $community.',
    SponsorAskState.unknown => 'Asked $who to sponsor it in $community.',
  };
}

/// She asked somebody to sponsor it there, and waits for what comes of it.
bool askOpen(PostInCommunity p) =>
    p.ask?.state == SponsorAskState.asked ||
    p.ask?.state == SponsorAskState.onItsWay;

/// What she can do about a post in a community.
enum PlaceAct {
  /// It's sponsored, or was there before.
  post,
  askSponsor,
  takeRequestBack,
  dontPost,
  takeOut,
}

/// What she can do about it there, each with its words. Empty if nothing.
Map<PlaceAct, String> placeActs(PostInCommunity p) {
  if (p.sponsoredBy != null) return {PlaceAct.post: 'Post it there'};
  if (askOpen(p)) return {PlaceAct.takeRequestBack: 'Take the request back'};
  final needsSponsor = p.why == PostWaitsFor.sponsor;
  const ask = {PlaceAct.askSponsor: 'Ask for a sponsor'};
  return switch (p.state) {
    PostInState.notThere =>
      p.ask == null ? ask : {PlaceAct.askSponsor: 'Ask somebody else'},
    PostInState.waiting => {
      if (needsSponsor) ...ask,
      PlaceAct.dontPost: "Don't post it there",
    },
    PostInState.unconfirmed ||
    PostInState.confirmed => {PlaceAct.takeOut: 'Take it out'},
    PostInState.tooFew =>
      needsSponsor ? ask : {PlaceAct.post: 'Post it there again'},
    PostInState.takenOut => needsSponsor ? ask : {PlaceAct.post: 'Put it back'},
    PostInState.unknown => {},
  };
}

String takeOutWords(String community) =>
    'It stays on your profile. What people said stays in $community.';

/// It was placed as she said not to.
String tooLateWords(String community) =>
    "Too late: it's in $community already. You can take it out.";

/// What deleting a post does in its communities. Null if it's in none, and
/// was to go to none.
String? deleteTakesOutWords(List<PostInCommunity> places, {DateTime? now}) {
  final there = <String>[], later = <String>[], waiting = <String>[];
  for (final p in places) {
    switch (p.state) {
      case PostInState.waiting:
        waiting.add(p.name);
      case PostInState.takenOut || PostInState.notThere:
        break;
      case PostInState.tooFew
          when p.untilMs != null &&
              !at(p.untilMs!).isAfter(now ?? DateTime.now()):
        break;
      default:
        (p.paused ? later : there).add(p.name);
    }
  }
  final words = [
    if (there.isNotEmpty) 'It goes from ${_all(there)} too.',
    if (later.isNotEmpty)
      '${_all(later)} ${later.length == 1 ? 'is' : 'are'} paused: it goes '
          'from there once you resume ${later.length == 1 ? 'it' : 'them'}.',
    if (there.isNotEmpty || later.isNotEmpty) 'What people said there stays.',
    if (waiting.isNotEmpty) "It isn't posted in ${_all(waiting)} then.",
  ];
  return words.isEmpty ? null : words.join(' ');
}

/// `Birds`, `Birds and Clouds`, `Birds, Clouds and Rivers`.
String _all(List<String> names) => names.length == 1
    ? names.single
    : '${names.sublist(0, names.length - 1).join(', ')} and ${names.last}';

/// A post's communities that it isn't in, though it was to go there: she
/// left them while it was on its way.
String leftOutWords(List<String> names) =>
    "Not in ${_all(names)}: you don't subscribe there any more.";

/// Why a post isn't taken: she left some of its communities while she wrote.
String leftWhileWritingWords(List<String> names) =>
    "you don't subscribe to ${_all(names)} any more. Take "
    '${names.length == 1 ? 'it' : 'them'} off, and post again.';

/// Over what the phone kept of a list or a thread, until her node answers:
/// it's [away], or the phone is still connecting to it.
String readBeforeWords(DateTime read, {required bool away, DateTime? now}) {
  final today = formatDate(read) == formatDate(now ?? DateTime.now());
  final on = today ? '' : ' on ${formatDate(read)}';
  return [
    if (away) "Your node can't be reached now.",
    'This is what was here$on at ${formatClock(read)}.',
  ].join(' ');
}

/// In place of something of her node's, while it can't be reached and the
/// phone has nothing of it from before.
const notKeptWords =
    "Your node can't be reached now, and this isn't kept on your phone.";

// ---- links (R6) ----

/// Before the first link into a community.
String linkShowsWords(String community) =>
    'The link shows that your node carries $community.';

/// On a thread opened from a link to a reply that doesn't show there. Null
/// if it does, or there's no thread to open.
String? noLinkedReplyWords(LinkedIn found) => switch (found) {
  LinkedIn.here || LinkedIn.noPost => null,
  LinkedIn.noReply => "That reply isn't here.",
  LinkedIn.notAsked =>
    "That reply isn't here, and your node couldn't ask another for it just "
        'now.',
  LinkedIn.checking =>
    'Your node has that reply and is still checking it. It shows here in a '
        'few minutes.',
  LinkedIn.notKept =>
    "That reply was found, and your node didn't keep it: there's no room for "
        "it, or it didn't pass your node's checks.",
};

/// A community that's paused here: a link through her node leads nowhere.
String noLinkWhilePausedWords(String community) =>
    '$community is paused, and your node gives nothing of it to anybody now. '
    'Resume it to share a link.';

/// A link to a post that her node doesn't have in that community.
String noLinkedPostWords(String community) =>
    "Your node doesn't have that post in $community. If it was posted just "
    'now, try again in a few minutes.';

/// A link into a community with the Front Page turned off.
const linkNeedsFrontPageWords =
    'This link leads into a community. To open it, turn on the Front Page: '
    'You, then Advanced.';

const linkNeedsNodeWords =
    "Your node can't be reached now. Open the link again once it can.";

// ---- looking without subscribing (R7) ----

/// Over a community, and over each of its threads.
String lookingWords(String community) =>
    "You're looking at $community without subscribing, as one node shows it. "
    "That node isn't told who you are.";

/// Under "What's checked", each with how it begins, which stands out.
const lookingChecked = [
  (
    'Your node checked',
    ' who signed each post and reply, that the words are theirs, and who the '
        'founding members are.',
  ),
  (
    "It didn't check",
    ' whether someone is a member, whether a post was confirmed, or whether a '
        'thread is closed. Subscribe, and your node checks all of it.',
  ),
];

/// Beside who wrote a reply: what it says they are there. Null if it says
/// nothing.
String? standingWords(LookedAtStanding checked) => switch (checked) {
  LookedAtStanding.noneNamed => null,
  LookedAtStanding.founding => 'Founding member',
  LookedAtStanding.unchecked => 'Not checked',
};

const uncheckedWords =
    "This person's reply says that a member's node vouched for them. Your "
    "node didn't check it.";

/// A post's files, which looking doesn't fetch.
String filesWords(int n) =>
    '$n ${n == 1 ? 'photo or video. It opens' : 'photos or videos. They open'} '
    'when you subscribe.';

const noRoomToLookWords =
    'Your node has no more room for looking around, and read no further. '
    'Forget one of these to make some.';

/// None of the nodes a link or a code names showed the community.
const nobodyShowedWords =
    "No node named for this community showed it. They may be off, or don't "
    'carry it any more.';

/// A link's post that the node shown doesn't list.
const notListedWords = "The post this link names isn't among those it shows.";

const lookFirstWords =
    'You can look at it first, without subscribing. The node that shows it '
    "isn't told who you are.";

// ---- sponsors (R5) ----

String needsSponsorWords(String community) =>
    'Somebody who can post in $community has to sponsor your post before it '
    'can go there. Ask one person at a time.';

/// Nobody can be asked: her node has to know where theirs is.
String nobodyToAskWords(String community) =>
    "Your node doesn't know anybody to ask in $community yet. It gets to know "
    'people there by what they post.';

/// While her node can't be reached: why nobody can be asked or answered.
const sponsorLaterWords =
    "Your node can't be reached now. You can do this once it can.";

/// Before a request goes: what's public already, and what stays between the
/// two.
String askingTellsWords(String who) =>
    "Your post is public already: it's on your profile. That you're asking "
    "$who, and your note, go to $who's node and to nobody else. It gets your "
    'profile too, so that $who sees who asks. Once the post is sponsored, '
    "your node posts it there. You can take the request back until then.";

/// After asking: how it stands.
String askedNowWords(SponsorAsk ask, String community) => switch (ask.state) {
  SponsorAskState.asked =>
    'Asked ${ask.sponsor}. What comes of it shows under your post.',
  SponsorAskState.onItsWay =>
    "${ask.sponsor}'s node hasn't answered yet. Yours goes on trying.",
  _ => askWords(ask, community),
};

String askedOfYouWords(int n) =>
    n == 1 ? '1 post to sponsor' : '$n posts to sponsor';

String asksYouWords(SponsorRequest r) =>
    '${r.author} asks you to sponsor a post in ${r.communityName}';

/// Who that is, as far as her node knows. A name is what somebody calls
/// themselves, and with her yes she stands by their post in public.
String whoAsksWords(SponsorRequest r) => [
  '${shortId(r.authorIdentity)}.',
  if (r.followed) 'You follow them.',
  if (r.member) "They're a member of ${r.communityName}.",
  if (!r.followed)
    r.member
        ? "You don't follow them, so only they say who they are."
        : "They aren't a member of ${r.communityName} and you don't follow "
              'them, so only they say who they are.',
].join(' ');

/// Nobody asks her, as far as what she reads now goes.
String nobodyAsksWords({required bool paused}) =>
    'Nobody asks you to sponsor a post now.'
    '${paused ? ' What comes in a community you paused shows once you '
              'resume it.' : ''}';

/// Before she sponsors one.
String sponsoringIsPublicWords(String community, String author) =>
    "It appears in $community as $author's post. That you sponsored it is "
    'public.';

/// To the post itself, with what it has besides its words.
String seePostWords(int files) => files == 0
    ? 'See the post'
    : 'See the post, with ${_counted(files, 'photo or video', 'photos or videos')}';

String sponsorAgainWords(String community, int againMs) =>
    "That's all you can sponsor in $community for now. You can again on "
    '${formatDate(at(againMs))}.';

/// What came of her yes.
String sponsorOutcomeWords(SponsorOutcome outcome, SponsorRequest r) =>
    switch (outcome.came) {
      SponsorCame.sponsored =>
        "You sponsored it. ${r.author}'s node posts it in "
            '${r.communityName} once it hears of it.',
      SponsorCame.limit when outcome.againMs != null => sponsorAgainWords(
        r.communityName,
        outcome.againMs!,
      ),
      SponsorCame.limit =>
        "That's all you can sponsor in ${r.communityName} for now.",
      SponsorCame.cant => "You can't sponsor a post in ${r.communityName} now.",
      SponsorCame.gone =>
        'That request is over: it was answered or taken back, or it ran out.',
      SponsorCame.unknown =>
        "Your node didn't sign it. A newer app can say why.",
    };

/// Her answer to a request went through, and only the word of it got lost.
const answerArrivedWords = 'Your node has your answer.';

/// A sponsorship she gave.
String sponsorshipWords(SponsorshipGiven s) => switch (s.state) {
  SponsorshipState.open =>
    'Not posted yet. It can be until '
        '${formatDate(at(s.givenMs).add(const Duration(days: 14)))}.',
  SponsorshipState.placed => 'Posted',
  SponsorshipState.withdrawn => 'You withdrew it',
  SponsorshipState.over => "It wasn't posted in its 14 days",
  SponsorshipState.unknown => 'Update the app to see how it stands',
};

String withdrawSponsorshipWords(String author) =>
    "$author can't post with it any more then. A post that's there already "
    'stays.';
