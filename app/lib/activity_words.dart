/// What an Activity entry says (ADR 0038 §3), in a social app's words, not
/// a log's (ADR 0031 §2).
library;

import 'communities.dart';
import 'community_membership.dart';
import 'format.dart';
import 'src/rust/api/osp.dart';

String _name(String name) => name.isEmpty ? 'Someone' : name;

/// "Jimmy", "Jimmy and Alice", "Jimmy, Alice and 3 others".
String names(List<ActivityName> people, int count) {
  final named = [for (final p in people) _name(p.name)];
  final others = count - named.length;
  if (named.isEmpty) return count == 1 ? 'Someone' : '$count people';
  if (others <= 0) {
    return named.length == 1
        ? named.first
        : '${named.sublist(0, named.length - 1).join(', ')} and ${named.last}';
  }
  return '${named.join(', ')} and $others ${others == 1 ? 'other' : 'others'}';
}

/// The post an entry is about: "your post “A walk by the river”".
String yourPost(String text) {
  final line = text.split('\n').first.trim();
  return line.isEmpty ? 'your post' : 'your post “$line”';
}

/// The entry's line.
String activityLine(ActivityItem e) {
  final who = e.people.isEmpty ? 'Someone' : _name(e.people.first.name);
  if (e.community case final about?) return _communityLine(e, about, who);
  return switch (e.kind) {
    'reply' when e.waiting =>
      "$who's reply to ${yourPost(e.postText)} is waiting for you",
    'reply' => '$who replied to ${yourPost(e.postText)}',
    'liked' => '${names(e.people, e.count)} liked ${yourPost(e.postText)}',
    'reshared' =>
      '${names(e.people, e.count)} reshared ${yourPost(e.postText)}',
    'followed' when e.people.isEmpty => 'Someone new follows you',
    'followed' => '$who follows you',
    'knows_you' => '$who says they know you',
    'reply_published' when e.people.isEmpty || e.people.first.name.isEmpty =>
      'Your reply is in the thread',
    'reply_published' => "Your reply is in $who's thread",
    // From a node newer than this app.
    'unknown' => "Something this version of the app can't show",
    _ => 'Something happened',
  };
}

/// What they said, if anything: the reply, or the note with "says they
/// know you". Of a community, what more there is to know.
String? activityQuote(ActivityItem e, {DateTime? now}) {
  if (e.community case final about?) return _communityMore(e.kind, about, now);
  if (e.kind == 'unknown') return 'Update the app to see it.';
  final text = e.text.trim();
  return text.isEmpty ? null : text;
}

/// An entry about a community (ADR 0048 §5.7).
String _communityLine(ActivityItem e, ActivityCommunity about, String who) {
  final community = communityName(about.id, about.name);
  final moderator = e.people.isEmpty ? null : e.people.first.name;
  return switch (e.kind) {
    'writer_offer' when about.done =>
      'You accepted being a Writer in $community',
    'writer_offer' => offerWords(moderator, community),
    'writer_suggested' => '$who was suggested as a Writer in $community',
    'membership_earned' => "You're a member of $community now",
    'community_no_node' ||
    'community_no_room' ||
    'community_stopped' => "$community isn't arriving any more",
    'leaving_undelivered' => "Your leaving of $community couldn't be delivered",
    'leaving_few_confirmed' =>
      'Fewer than 3 nodes confirmed your leaving of $community',
    _ => 'Something happened in $community',
  };
}

String? _communityMore(
  String kind,
  ActivityCommunity about,
  DateTime? now,
) => switch (kind) {
  'writer_offer' when !about.done && about.openUntilMs != null =>
    'Open until ${formatWhen(DateTime.fromMillisecondsSinceEpoch(about.openUntilMs!.toInt()), now: now)}',
  'writer_suggested' when about.done => 'A moderator has recognized them',
  'membership_earned' =>
    'Your membership renews on its own while your node keeps helping.',
  'community_no_node' =>
    'Your node has no node to pull it from. You can add a contact.',
  'community_no_room' =>
    'It needs more room than its share of your community budget.',
  'leaving_undelivered' =>
    "No other node confirmed it in 30 days. It'll go out if you subscribe "
        'again.',
  'leaving_few_confirmed' =>
    "It did reach the community. There's nothing you need to do.",
  _ => null,
};
