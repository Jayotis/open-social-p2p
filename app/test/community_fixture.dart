import 'dart:async';
import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/src/rust/api/osp.dart';

import 'shell_test.dart' show nodeStatus;

/// A screen as tall as a phone's, where a few replies fit.
void phoneSized(WidgetTester tester) {
  tester.view.devicePixelRatio = 3;
  tester.view.physicalSize = const Size(1200, 2700);
  addTearDown(tester.view.reset);
}

/// The node, as far as reading communities goes (Doc 46, R1 to R3).
class FakeApp implements OspApp {
  /// What a page of posts is, by where it begins.
  CommunityPostsPage Function(String? id, bool newest, CommunityPostPlace?)
  posts = (_, _, _) => const CommunityPostsPage(posts: []);

  /// What a page of a thread is, by what it's under and where it begins.
  CommunityThreadView Function(String? under, CommunityReplyPlace?) replies =
      (_, _) => view([]);
  final threadsAsked = <(String?, String?)>[];
  final looked = <(String, int)>[];
  CommunityLookedFor? found;
  CommunityAboutView about = const CommunityAboutView(
    founders: [],
    rules: '',
    noLongerFits: false,
    profile: CommunityShowsProfile.notAsked,
  );
  List<CommunitySub> subs = [];

  @override
  Future<CommunityPostsPage> communityPosts({
    String? id,
    required bool newest,
    CommunityPostPlace? after,
    required int limit,
  }) async {
    await silent?.future;
    return posts(id, newest, after);
  }

  /// Until it completes, the node doesn't answer what she asks to read.
  Completer<void>? silent;

  @override
  Future<CommunityThreadView> communityThread({
    required String id,
    required String post,
    String? under,
    required bool newest,
    CommunityReplyPlace? after,
    required bool keep,
  }) async {
    threadsAsked.add((under, after?.reply));
    await silent?.future;
    return replies(under, after);
  }

  /// What the phone kept of an earlier look.
  SavedCommunityPosts? keptPosts;
  final keptThreads = <String, SavedCommunityThread>{};

  @override
  Future<SavedCommunityPosts?> savedCommunityPosts() async => keptPosts;

  @override
  Future<SavedCommunityThread?> savedCommunityThread({
    required String id,
    required String post,
  }) async => keptThreads[post];

  @override
  Future<void> communityThreadLooked({
    required String id,
    required String post,
    required int upto,
  }) async => looked.add((post, upto));

  @override
  Future<CommunityLookedFor> communityLookForMore({
    required String id,
    required String post,
  }) async => found!;

  @override
  Future<CommunityAboutView> communityAbout({required String id}) async =>
      aboutFails ? throw Exception('no contact') : about;
  bool aboutFails = false;

  @override
  Future<CommunityList> communitySubscriptions() async =>
      CommunityList(subscriptions: subs, leavings: const []);

  @override
  Future<List<SponsorRequest>> sponsorRequests() async => [];

  @override
  Future<SponsorshipsGiven> communitySponsorships({required String id}) async =>
      const SponsorshipsGiven(given: []);

  /// The files asked for, each with the community it was opened in.
  final opened = <(String?, String)>[];

  @override
  Future<String> mediaUrl({
    required String blob,
    required String mediaType,
  }) async {
    opened.add((null, blob));
    throw Exception('no files here');
  }

  @override
  Future<String> communityMediaUrl({
    required String id,
    required String blob,
    required String mediaType,
  }) async {
    opened.add((id, blob));
    throw Exception('no files here');
  }

  @override
  Future<void> block({required String kind, required String id}) async {}

  @override
  SavedFeed? savedFeed() => null;

  @override
  Future<CommunityBudgetState> communityBudget() async =>
      const CommunityBudgetState(
        budgetMb: 1,
        countedBytes: 0,
        underFloor: false,
      );

  @override
  Future<NodeStatus> status() async => nodeStatus();

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

const day = Duration(days: 1);
final start = DateTime(2026, 12, 1, 12).millisecondsSinceEpoch;

Post ordinary(
  String id,
  String author,
  String text, [
  List<Media> media = const [],
]) => Post(
  regions: const [],
  id: id,
  author: author,
  authorIdentity: 'id-$author',
  published: '2026-12-01T00:00:00Z',
  text: text,
  media: media,
  resharerHosts: false,
  liked: false,
  opened: false,
);

CommunityPostItem posted(
  String id, {
  String author = 'Alice',
  String text = 'Tomatoes are in',
  int replies = 0,
  int? fresh,
  bool mayLack = false,
  int? closedMs,
  bool paused = false,
  List<Media> media = const [],
  CommunityNotShown? gone,
  bool profile = false,
  bool follow = false,
  bool suggest = false,
}) => CommunityPostItem(
  hasProfile: profile,
  canFollow: follow,
  canSuggest: suggest,
  community: 'gardeners',
  communityName: 'Gardeners',
  id: id,
  authorIdentity: 'id-$author',
  author: author,
  placedMs: start,
  post: gone == null ? ordinary(id, author, text, media) : null,
  notShown: gone,
  confirmed: true,
  paused: paused,
  closedMs: closedMs,
  replies: replies,
  newReplies: fresh,
  mayLack: mayLack,
);

CommunityReplyItem said(
  String id, {
  String? under,
  String author = 'Bob',
  String? text,
  int depth = 0,
  int answers = 0,
  int left = 0,
  bool fresh = false,
  bool own = false,
  bool waiting = false,
  int? ms,
  CommunityNotShown? gone,
  List<CommunityReaction> reactions = const [],
  bool profile = false,
  bool follow = false,
  bool suggest = false,
}) => CommunityReplyItem(
  hasProfile: profile,
  canFollow: follow,
  canSuggest: suggest,
  id: id,
  parent: under,
  authorIdentity: 'id-$author',
  author: author,
  own: own,
  publishedMs: ms ?? start + _said++,
  text: gone == null ? (text ?? 'reply $id') : null,
  notShown: gone,
  isNew: fresh,
  waiting: waiting,
  depth: depth,
  answers: answers,
  answersLeft: left,
  reactions: reactions,
  otherReactions: 0,
);

/// Replies come in the order a test makes them.
int _said = 0;

/// What a member may write, with whatever a test needs otherwise.
CommunityMayReply may({
  bool active = true,
  bool text = true,
  int left = 97,
  int aDay = 100,
  bool close = false,
  CommunityShowsProfile profile = CommunityShowsProfile.no,
}) => CommunityMayReply(
  active: active,
  text: text,
  left: left,
  aDay: aDay,
  dayEndsMs: start + 3600 * 1000,
  close: close,
  profile: profile,
);

const quiet = CommunityThreadReading(
  missing: 0,
  earlier: false,
  found: 0,
  membersUncertain: false,
  newcomersUncertain: false,
  lookForMore: false,
);

CommunityThreadView view(
  List<CommunityReplyItem> replies, {
  CommunityPostItem? post,
  List<CommunityReaction> reactions = const [],
  List<CommunityReplyItem> above = const [],
  bool aboveMore = false,
  CommunityReplyPlace? next,
  CommunityThreadReading reading = quiet,
  CommunityMayReply? mayReply,
  int upto = 7,
}) => CommunityThreadView(
  post: post ?? posted('tomatoes', replies: replies.length),
  reactions: reactions,
  otherReactions: 0,
  above: above,
  aboveMore: aboveMore,
  replies: replies,
  next: next,
  reading: reading,
  upto: upto,
  may: mayReply ?? may(),
);
