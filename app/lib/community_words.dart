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
String? replyGoneWords(CommunityReplyItem r) => switch (r.notShown) {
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
