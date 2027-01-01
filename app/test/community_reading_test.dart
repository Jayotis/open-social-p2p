import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/community_words.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/community_thread_screen.dart';
import 'package:osp_app/screens/front_page_tab.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

import 'plain_words.dart';
import 'shell_test.dart' show nodeStatus;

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
  );
  List<CommunitySub> subs = [];

  @override
  Future<CommunityPostsPage> communityPosts({
    String? id,
    required bool newest,
    CommunityPostPlace? after,
    required int limit,
  }) async => posts(id, newest, after);

  @override
  Future<CommunityThreadView> communityThread({
    required String id,
    required String post,
    String? under,
    required bool newest,
    CommunityReplyPlace? after,
  }) async {
    threadsAsked.add((under, after?.reply));
    return replies(under, after);
  }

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
      about;

  @override
  Future<List<CommunitySub>> communitySubscriptions() async => subs;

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
}) => CommunityPostItem(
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
  CommunityNotShown? gone,
  List<CommunityReaction> reactions = const [],
}) => CommunityReplyItem(
  id: id,
  parent: under,
  authorIdentity: 'id-$author',
  author: author,
  own: false,
  publishedMs: start + id.hashCode % 1000,
  text: gone == null ? (text ?? 'reply $id') : null,
  notShown: gone,
  isNew: fresh,
  depth: depth,
  answers: answers,
  answersLeft: left,
  reactions: reactions,
  otherReactions: 0,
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
  CommunityReplyPlace? next,
  CommunityThreadReading reading = quiet,
  int upto = 7,
}) => CommunityThreadView(
  post: post ?? posted('tomatoes', replies: replies.length),
  reactions: reactions,
  otherReactions: 0,
  above: above,
  aboveMore: false,
  replies: replies,
  next: next,
  reading: reading,
  upto: upto,
);

void main() {
  late Directory root;
  late FakeApp app;
  late HomeNode node;

  setUp(() {
    root = Directory.systemTemp.createTempSync('community_reading_test');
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
      paired: '2026-11-14T00:00:00Z',
    );
    node.reachability = Reachability.online;
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  Future<void> show(WidgetTester tester, Widget screen) async {
    await tester.pumpWidget(MaterialApp(home: screen));
    await tester.pumpAndSettle();
  }

  Future<void> joined(WidgetTester tester) => show(
    tester,
    Scaffold(
      body: FrontPageTab(node: node, open: (_) {}),
    ),
  );

  Future<void> thread(WidgetTester tester, {String? under}) => show(
    tester,
    CommunityThreadScreen(
      node: node,
      community: 'gardeners',
      communityName: 'Gardeners',
      post: 'tomatoes',
      under: under,
      look: ThreadLook(),
    ),
  );

  group('Joined', () {
    testWidgets('a card says where, who, what and how much talk', (
      tester,
    ) async {
      app.posts = (_, _, _) => CommunityPostsPage(
        posts: [
          posted('a', replies: 24, fresh: 3, mayLack: true, closedMs: start),
          posted('b', author: 'Bob', text: 'Beans', replies: 1),
          posted('c', replies: 2, gone: CommunityNotShown.deleted),
        ],
      );
      await joined(tester);
      expect(find.text('Gardeners'), findsNWidgets(3));
      expect(find.text('Alice'), findsOneWidget);
      expect(find.text('Tomatoes are in'), findsOneWidget);
      expect(find.text('24+ replies'), findsOneWidget);
      expect(find.text('3 new'), findsOneWidget);
      expect(find.text('Closed'), findsOneWidget);
      expect(find.text('1 reply'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.text('Original post deleted by its author'),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      expectPlainWords(tester);
    });

    testWidgets('with no subscription it says what a community is', (
      tester,
    ) async {
      await node.communities.refresh();
      await joined(tester);
      expect(
        find.text(nothingJoinedWords(subscribed: false, reading: false)),
        findsOneWidget,
      );
      expect(find.text('Subscriptions'), findsOneWidget);
      expectPlainWords(tester);
    });

    testWidgets('what comes while she reads moves nothing until she asks', (
      tester,
    ) async {
      var list = [posted('a', text: 'First'), posted('b', text: 'Second')];
      app.posts = (_, _, _) => CommunityPostsPage(posts: list);
      await joined(tester);
      // A reply brings the second to the top, and its count is told where
      // it stands.
      list = [
        posted('b', text: 'Second', replies: 5),
        posted('a', text: 'First'),
      ];
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('5 replies'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('First')).dy,
        lessThan(tester.getTopLeft(find.text('Second')).dy),
      );
      await tester.tap(find.text("Show what's new"));
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(find.text('Second')).dy,
        lessThan(tester.getTopLeft(find.text('First')).dy),
      );
      expect(find.text("Show what's new"), findsNothing);
    });

    testWidgets('asks for no file but a still that is on her node', (
      tester,
    ) async {
      Media photo(String blob, {bool? still}) => Media(
        isVideo: false,
        blob: blob,
        mediaType: 'image/webp',
        size: 1000,
        width: 4,
        height: 3,
        thumbnailBlob: 'still-$blob',
        onNode: true,
        stillOnNode: still,
      );
      app.posts = (_, _, _) => CommunityPostsPage(
        posts: [
          posted('a', media: [photo('one', still: true)]),
          posted('b', media: [photo('two')]),
        ],
      );
      await joined(tester);
      expect(app.opened, [('gardeners', 'still-one')]);
    });

    testWidgets('a paused community is marked, and the order she chose is '
        'kept', (tester) async {
      final asked = <bool>[];
      app.posts = (_, newest, _) {
        asked.add(newest);
        return CommunityPostsPage(posts: [posted('a', paused: true)]);
      };
      await joined(tester);
      expect(find.text('Paused'), findsOneWidget);
      await tester.tap(find.text('Latest talk'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Newest posts first'));
      await tester.pumpAndSettle();
      await tester.pumpWidget(const SizedBox());
      await joined(tester);
      expect(asked.first, false);
      expect(asked.last, true);
      expect(find.text('Newest posts'), findsOneWidget);
      expectPlainWords(tester);
    });

    testWidgets("somebody's post is gone once she blocked them in its "
        'thread', (tester) async {
      var list = [posted('a', author: 'Bob'), posted('b', text: 'Second')];
      app.posts = (_, _, _) => CommunityPostsPage(posts: list);
      app.replies = (_, _) => view([], post: list.first);
      await joined(tester);
      await tester.tap(find.text('Bob'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('More about Bob'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Block Bob'));
      await tester.pumpAndSettle();
      app.replies = (_, _) => view(
        [],
        post: posted('a', author: 'Bob', gone: CommunityNotShown.blocked),
      );
      list = [list.last];
      await tester.tap(find.text('Block'));
      await tester.pumpAndSettle();
      expect(find.text('Someone you blocked'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.text('Bob'), findsNothing);
      expect(find.text('Second'), findsOneWidget);
      expect(find.text("Show what's new"), findsNothing);
    });

    testWidgets('an empty list fills by itself', (tester) async {
      var list = <CommunityPostItem>[];
      app.posts = (_, _, _) => CommunityPostsPage(posts: list);
      await joined(tester);
      list = [posted('a', text: 'First')];
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('First'), findsOneWidget);
      expect(find.text("Show what's new"), findsNothing);
    });

    testWidgets('more posts come after the last, and none twice', (
      tester,
    ) async {
      const place = CommunityPostPlace(
        ms: 1,
        community: 'gardeners',
        post: 'a',
      );
      app.posts = (_, _, after) => after == null
          ? CommunityPostsPage(
              posts: [posted('a', text: 'First')],
              next: place,
            )
          : CommunityPostsPage(
              posts: [
                posted('a', text: 'First'),
                posted('b', text: 'Second'),
              ],
            );
      await joined(tester);
      await tester.tap(find.text('More posts'));
      await tester.pumpAndSettle();
      expect(find.text('First'), findsOneWidget);
      expect(find.text('Second'), findsOneWidget);
      expect(find.text('More posts'), findsNothing);
    });

    testWidgets(
      'a thread she comes back from is told as seen, and read again',
      (tester) async {
        var read = 0;
        app.posts = (_, _, _) {
          read++;
          return CommunityPostsPage(
            posts: [posted('tomatoes', replies: 2, fresh: 2)],
          );
        };
        app.replies = (_, _) => view([said('one')], upto: 41);
        await joined(tester);
        await tester.tap(find.text('Tomatoes are in'));
        await tester.pumpAndSettle();
        expect(find.text('reply one'), findsOneWidget);
        expect(app.looked, isEmpty, reason: 'she is still looking');
        final before = read;
        await tester.pageBack();
        await tester.pumpAndSettle();
        expect(app.looked, [('tomatoes', 41)]);
        expect(read, greaterThan(before));
      },
    );
  });

  group('A thread', () {
    testWidgets('shows replies under what they answer, and what stands in', (
      tester,
    ) async {
      app.replies = (_, _) => view(
        [
          said('one', author: 'Bob', text: 'Mine too', answers: 2),
          said(
            'two',
            under: 'one',
            author: 'Alice',
            text: 'Which sort?',
            depth: 1,
            reactions: const [CommunityReaction(emoji: '👍', count: 2)],
          ),
          said(
            'three',
            under: 'one',
            depth: 1,
            answers: 1,
            gone: CommunityNotShown.blocked,
          ),
          said('four', under: 'three', text: 'I disagree', depth: 2),
          said('five', answers: 1, gone: CommunityNotShown.deleted),
          said('six', under: 'five', text: 'Still here', depth: 1),
        ],
        reactions: const [
          CommunityReaction(emoji: '🍅', count: 3, own: 'mine'),
        ],
      );
      await thread(tester);
      expect(find.text('Tomatoes are in'), findsOneWidget);
      expect(find.text('🍅 3'), findsOneWidget);
      expect(find.text('👍 2'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('Which sort?')).dx,
        greaterThan(tester.getTopLeft(find.text('Mine too')).dx),
      );
      expect(find.text('Someone you blocked'), findsOneWidget);
      expect(find.text('I disagree'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.text('Still here'),
        100,
        scrollable: find.byType(Scrollable).first,
      );
      expect(find.text('Deleted by its author'), findsOneWidget);
      expectPlainWords(tester);
    });

    testWidgets('a branch folds and unfolds', (tester) async {
      app.replies = (_, _) => view([
        said('one', author: 'Bob', text: 'Mine too', answers: 1),
        said('two', under: 'one', text: 'Which sort?', depth: 1),
        said('three', text: 'Another', author: 'Jo'),
      ]);
      await thread(tester);
      await tester.tap(find.text('Bob').first);
      await tester.pumpAndSettle();
      expect(find.text('Which sort?'), findsNothing);
      expect(find.text('+1'), findsOneWidget);
      expect(find.text('Another'), findsOneWidget);
      await tester.tap(find.text('Bob').first);
      await tester.pumpAndSettle();
      expect(find.text('Which sort?'), findsOneWidget);
    });

    testWidgets('further answers come under the reply they answer', (
      tester,
    ) async {
      app.replies = (under, after) => under == null
          ? view([
              said('one', text: 'Mine too', answers: 3, left: 2),
              said('two', under: 'one', text: 'First answer', depth: 1),
              said('last', text: 'Another talk'),
            ])
          : view([
              said('three', under: 'one', text: 'Second answer'),
              said('four', under: 'one', text: 'Third answer'),
            ]);
      await thread(tester);
      await tester.tap(find.text('2 more replies'));
      await tester.pumpAndSettle();
      expect(app.threadsAsked.last, ('one', 'two'));
      final ys = [
        for (final text in [
          'First answer',
          'Second answer',
          'Third answer',
          'Another talk',
        ])
          tester.getTopLeft(find.text(text)).dy,
      ];
      expect([...ys]..sort(), ys);
      expect(
        tester.getTopLeft(find.text('Third answer')).dx,
        tester.getTopLeft(find.text('First answer')).dx,
      );
      expect(find.textContaining('more repl'), findsNothing);
    });

    testWidgets('past the fourth level it goes on in a page of its own', (
      tester,
    ) async {
      app.replies = (under, _) => under == null
          ? view([
              said('a', text: 'level one', answers: 1),
              said('b', text: 'level two', depth: 1, answers: 1),
              said('c', text: 'level three', depth: 2, answers: 1),
              said('d', text: 'level four', depth: 3, answers: 1, left: 1),
            ])
          : view(
              [said('e', text: 'level five')],
              above: [
                said('a', text: 'level one'),
                said('b', text: 'level two'),
                said('c', text: 'level three'),
                said('d', text: 'level four'),
              ],
            );
      await thread(tester);
      expect(find.text('level five'), findsNothing);
      await tester.tap(find.text('Continue this thread'));
      await tester.pumpAndSettle();
      expect(app.threadsAsked.last, ('d', null));
      // What it goes on from, and the way to all the rest.
      expect(find.text('level five'), findsOneWidget);
      expect(find.text('level four'), findsOneWidget);
      expect(find.text('level three'), findsNothing);
      await tester.tap(find.text('Show 3 replies above'));
      await tester.pumpAndSettle();
      expect(find.text('level one'), findsOneWidget);
      expect(find.text('level three'), findsOneWidget);
      expectPlainWords(tester);
      await tester.tap(find.text('See the whole thread'));
      await tester.pumpAndSettle();
      expect(app.threadsAsked.last, (null, null));

      // She leaves the whole thread, which counts as seen, and then the
      // page about one branch, which doesn't: what's new elsewhere stays.
      expect(app.looked, isEmpty);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(app.looked, [('tomatoes', 7)]);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(app.looked, [('tomatoes', 7)]);
    });

    testWidgets('new replies wait for her, and a button goes to the next', (
      tester,
    ) async {
      var rows = [
        for (var i = 0; i < 40; i++)
          said('old$i', text: 'An older reply, number $i'),
      ];
      app.replies = (_, _) => view(rows);
      await thread(tester);
      expect(find.text('Show new replies'), findsNothing);
      rows = [...rows, said('fresh', text: 'Just now', fresh: true)];
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Show new replies'));
      await tester.pumpAndSettle();
      expect(find.text('Just now'), findsNothing, reason: 'far down');
      await tester.tap(find.text('1 new'));
      await tester.pumpAndSettle();
      expect(find.text('Just now').hitTestable(), findsOneWidget);
    });

    testWidgets('it says what the node has of it, and looks for more', (
      tester,
    ) async {
      app.replies = (_, _) => view(
        [said('one')],
        reading: const CommunityThreadReading(
          missing: 12,
          earlier: false,
          found: 0,
          membersUncertain: false,
          newcomersUncertain: false,
          lookForMore: true,
        ),
      );
      app.found = const CommunityLookedFor(
        replies: 9,
        recovered: 9,
        notKept: 0,
        reading: CommunityThreadReading(
          missing: 3,
          earlier: false,
          found: 0,
          membersUncertain: false,
          newcomersUncertain: false,
          lookForMore: true,
        ),
      );
      await thread(tester);
      expect(
        find.text('12 replies went from your node to make room.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Look for more'));
      await tester.pumpAndSettle();
      expect(
        find.text("Found 9 of the 12. 3 still aren't here."),
        findsOneWidget,
      );
      expectPlainWords(tester);
    });

    testWidgets('a closed one and one taken out say so', (tester) async {
      app.replies = (_, _) => view(
        [said('one')],
        post: posted(
          'tomatoes',
          replies: 1,
          closedMs: start,
          gone: CommunityNotShown.withdrawn,
        ),
      );
      await thread(tester);
      expect(
        find.text('Original post taken out of Gardeners by its author'),
        findsOneWidget,
      );
      expect(
        find.text("Closed on 2026-12-01. New replies aren't taken."),
        findsOneWidget,
      );
    });
  });

  testWidgets("a community's page has its posts, About and Rules", (
    tester,
  ) async {
    app.posts = (id, _, _) =>
        CommunityPostsPage(posts: [if (id == 'gardeners') posted('a')]);
    app.about = CommunityAboutView(
      name: 'Gardeners',
      foundedMs: start,
      founders: const [
        CommunityPersonView(identity: 'id-Alice', name: 'Alice'),
      ],
      rules: 'Be kind.\nNo peat.',
      repliesSinceMs: start,
      noLongerFits: true,
    );
    await show(
      tester,
      CommunityScreen(node: node, id: 'gardeners', name: 'gard'),
    );
    expect(find.text('Gardeners'), findsOneWidget, reason: 'only its title');
    expect(find.text('Tomatoes are in'), findsOneWidget);
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(find.text('Founded on 2026-12-01'), findsOneWidget);
    expect(find.text('Alice'), findsOneWidget);
    expect(
      find.text('Your node keeps replies since 2026-12-01.'),
      findsOneWidget,
    );
    expect(find.textContaining('no longer fits'), findsOneWidget);
    expectPlainWords(tester);
    await tester.tap(find.text('Rules'));
    await tester.pumpAndSettle();
    expect(find.text('Be kind.\nNo peat.'), findsOneWidget);
  });

  test('what a look brought is told in plain words', () {
    CommunityLookedFor look({
      int replies = 0,
      int recovered = 0,
      int notKept = 0,
      int missing = 0,
    }) => CommunityLookedFor(
      replies: replies,
      recovered: recovered,
      notKept: notKept,
      reading: CommunityThreadReading(
        missing: missing,
        earlier: false,
        found: 0,
        membersUncertain: false,
        newcomersUncertain: false,
        lookForMore: true,
      ),
    );
    expect(lookedWords(look(replies: 12, recovered: 12)), 'All 12 are back.');
    expect(
      lookedWords(look(replies: 9, recovered: 9, missing: 1)),
      "Found 9 of the 10. 1 still isn't here.",
    );
    expect(lookedWords(look(replies: 14)), 'Found 14 earlier replies.');
    expect(
      lookedWords(look(replies: 3, recovered: 2)),
      'All 2 are back. Found 1 earlier reply.',
    );
    expect(lookedWords(look()), 'Nothing more was found this time.');
    expect(
      lookedWords(look(notKept: 5)),
      startsWith('5 were found and not kept'),
    );
  });

  test('nothing says that a thread is complete, or that it is behind', () {
    final said = readingWords(
      CommunityThreadReading(
        sinceMs: start,
        missing: 1,
        earlier: true,
        found: 120,
        membersUncertain: true,
        newcomersUncertain: true,
        lookForMore: true,
      ),
    );
    expect(said, hasLength(4));
    expect(said.first, '1 reply went from your node to make room.');
    expect(said[1], contains('120 earlier replies found so far'));
    for (final line in said) {
      expect(line.toLowerCase(), isNot(contains('complete')));
      expect(line.toLowerCase(), isNot(contains('behind')));
    }
    expect(readingWords(quiet), isEmpty);
  });
}
